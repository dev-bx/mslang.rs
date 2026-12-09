"""Сверяет фактические входы PHPUnit с тестами Rust. Запускает PHPUnit на временной копии тестов."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

root = Path(__file__).resolve().parents[2]
php, rust = root/"php", root/"rust"
args = argparse.ArgumentParser()
args.add_argument("--check", action="store_true")
options = args.parse_args()
groups = json.loads((rust/"tests/reference.json").read_text())
by_name = {g["name"]:g["checks"] for g in groups}
limits = re.findall(r"function test(\w+)\(", (php/"tests/TestLimits.php").read_text())
limit_names = dict(zip(limits, [g["name"] for g in groups if g["suite"]=="limits"], strict=True))

def tokens(s):
    # Пробелы вне строк и комментарии не меняют соответствие сценариев.
    parts=re.findall(r'''"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|//[^\n]*|/\*[\s\S]*?\*/|\w+|[^\s]''',s)
    return [p for p in parts if not p.startswith(("//","/*"))]

with TemporaryDirectory() as tmp:
    directory = Path(tmp)
    trace = directory/"inputs.jsonl"
    results = directory/"results.jsonl"
    results.touch()
    files = []
    for filename in ("Test.php","TestBugs.php","TestLimits.php"):
        source = (php/"tests"/filename).read_text().replace("__DIR__",repr(str(php/"tests")))
        source,count = re.subn(r"(function createCodeContext\([^)]*\)(?::[^\n{]+)?\s*\{)",
            r"""\1
        file_put_contents(getenv('MSLANG_TRACE'), json_encode([$this->name(), $text]) . PHP_EOL, FILE_APPEND);""", source)
        if count!=1:
            raise SystemExit(f"createCodeContext: {filename}")
        source = source.replace("return $this->createCodeContext($text)->exec(true);", """
        $result = $this->createCodeContext($text)->exec(true);
        $value = $result?->getValue();
        if (is_string($value) || is_bool($value) || (is_numeric($value) && is_finite((float)$value))) {
            file_put_contents(getenv('MSLANG_RESULTS'), json_encode([$this->name(), $text, $value]) . PHP_EOL, FILE_APPEND);
        }
        return $result;""")
        files.append(directory/filename)
        files[-1].write_text(source)
    subprocess.run([php/"vendor/bin/phpunit","-c",php/"tests/phpunit.xml",*files],
                   env={**os.environ,"MSLANG_TRACE":str(trace),"MSLANG_RESULTS":str(results),"XDEBUG_MODE":"off"},check=True)
    inputs=[json.loads(line) for line in trace.read_text().splitlines()]
    values={(name,src):v for name,src,v in map(json.loads,results.read_text().splitlines())}

variants={}
# В этих тестах PHP создаёт пустой контекст для проверки API хоста.
host_setup={"106_IndexOfEntryName","108_FunctionParameterDefaultType","Bug04_BooleanToNumber",
           "Bug09_GetRequiredCount","Bug10_UndefinedCastAs","Feat33_TimezoneDeterministic",
           "P2_06_ArrayNullRawValue",limit_names["AllocBudgetHostArrayStrings"]}
for method,src in inputs:
    name=re.sub(r"^test(?:MSLang)?","",method)
    name=limit_names.get(name,name)
    checks=by_name[name]
    if any(c["src"]==src for c in checks):
        continue
    if name in host_setup and src in ("return 0;","return 1;"):
        continue
    matches=[c for c in checks if tokens(c["src"])==tokens(src)]
    if matches:
        sample={**matches[0],"src":src}
    elif name=="022" and tokens(src)[2] in ("'\\r\\n'",'"\\r\\n"'):
        sample={"src":src,"valueType":4,"value":"\\r\\n" if tokens(src)[2][0]=="'" else "\r\n"}
    elif name=="069_UserFuncExtraArgsWarning":
        sample={"src":src,"value":1,"valueType":3}
    else:
        raise SystemExit(f"Новый сценарий PHP требует переноса: {method} {src!r}")
    if "value" in sample and (method,src) in values:
        sample["value"]=values[method,src]
    dest=variants.setdefault(name,[])
    if sample not in dest:
        dest.append(sample)
output=json.dumps(variants,ensure_ascii=False,indent=2)+"\n"
target=rust/"tests/php-variants.json"
if options.check:
    if target.read_text()!=output:
        raise SystemExit("Изменились входы PHPUnit")
else:
    target.write_text(output)


"""Проверка Rust-копий при наличии соседних репозиториев PHP и TS."""
from pathlib import Path
import json
import re
import subprocess

root = Path(__file__).resolve().parents[2]
rust, php, ts = (root / name for name in ("rust", "php", "ts"))

def require(ok, message):
    if not ok:
        raise SystemExit(message)

for directory in ("scripts", "ast"):
    def corpus(repo):
        return {p.name: p.read_bytes() for p in (repo/"tests"/directory).iterdir() if p.is_file()}
    require(corpus(rust) == corpus(php) == corpus(ts), f"Различия в tests/{directory}")
    stems = set(p.stem for p in (rust/"tests"/directory).glob("*.msl"))
    label = "script" if directory == "scripts" else "ast"
    listed = set(re.findall(label + r'!\(\s*\w+,\s*"([^"]+)"', (rust/"tests/cross.rs").read_text()))
    require(stems == listed, f"Неполный список Rust-тестов {directory}")

constants = (rust/"src/constants.rs").read_text()
for name in ("VariableType","LexerType","NodeType","CompareType","InterpreterNodeType","ContextType"):
    module = re.sub(r"(?<!^)([A-Z])",r"_\1",name).lower()
    block = constants.split(f"pub mod {module} {{",1)[1].split("\n}",1)[0]
    native = dict(re.findall(r"pub const (\w+): i32 = (-?\d+);",block))
    reference = dict(re.findall(r"const\s+(\w+)\s*=\s*(-?\d+)\s*;",(php/"src"/f"{name}.php").read_text()))
    require(native and native == reference, f"Различия в {name}")

machine_codes = dict(re.findall(r'pub const (\w+): &str = "(\w+)";', constants))
expected_codes = dict(re.findall(r"public const (\w+) = '(\w+)';", (php/"src/Exception/ErrorCode.php").read_text()))
require(machine_codes == expected_codes, "Различия в ErrorCode")

method_table = (rust/"src/methods.rs").read_text()
namespaces = dict(re.findall(r'"(\w+)" => &\[([^\]]*)\]', method_table))
classes = {
    "Value":"StackVariable", "StringValue":"StackVariableString", "ArrayValue":"StackVariableArray",
    "NumberValue":"StackVariableNumber", "DateTime":"StackVariableDateTime", "Array":"ArrayConstructor",
    "String":"StringStaticFunctions", "Math":"MathFunctions", "JSON":"JsonFunctions",
    **{name:name+"Functions" for name in ("Base64","Hash","Number","Object","Url")},
}
require(set(namespaces) == set(classes), "Различия в пространствах имён встроенных методов")
for name, filename in classes.items():
    expected = set(re.findall(r"function\s+funcInvoke_?(\w+?)(?:Args|Return)?\s*\(", (php/"src"/(filename+".php")).read_text()))
    actual = set(re.findall(r'"(\w+)"', namespaces[name]))
    if name == "ArrayValue":
        dispatch = (php/"src/Interpreter.php").read_text().split("const ARRAY_CALLBACK_METHODS = [", 1)[1].split("];", 1)[0]
        expected.update(re.findall(r"'(\w+)'\s*=>", dispatch))
    require({s.lower() for s in actual} == {s.lower() for s in expected}, f"{name}: различия в методах {actual ^ expected}")
version = (rust/"src/lib.rs").read_text()
for name,source in (("LANGUAGE_VERSION","VERSION"),("REVISION","REVISION")):
    value = re.search(rf'const {name}:\s*&str\s*=\s*"([^"]+)"',version)[1]
    require(value == re.search(rf"const {source} = '([^']+)'",(php/"src/Version.php").read_text())[1], name)
    require(value == re.search(rf"{source}:\s*'([^']+)'",(ts/"src/version.ts").read_text())[1], name)

cases = json.loads((rust/"tests/reference.json").read_text())
for suite,php_file in (("tests","Test"),("bugs","TestBugs"),("limits","TestLimits")):
    names=[g["name"] for g in cases if g["suite"]==suite]
    ts_names=re.findall(r"^test\('([^']+)'",(ts/"tests"/f"{suite}.ts").read_text(),re.M)
    php_names=re.findall(r"function test(?:MSLang)?(\w+)\(",(php/"tests"/f"{php_file}.php").read_text())
    require(len(names)==len(set(names)) and names==ts_names, f"Различия в {suite}.ts")
    require(len(names)==len(php_names) if suite=="limits" else set(names)==set(php_names),f"Различия в {php_file}.php")
subprocess.run(["node",rust/"tools/test-groups.mjs","--check"],check=True)
subprocess.run(["node","--import","tsx","tests/mirror.ts"],cwd=ts,check=True)
fuzz = subprocess.check_output(["node", "--import", "tsx", "tests/fuzz.ts", "--count", "500", "--seed", "1"], cwd=ts)
fuzz_fixture = rust/"tests/fuzz-seed-1.jsonl"
require(fuzz == fuzz_fixture.read_bytes(), "Изменился корпус фаззера seed 1")
subprocess.run(["php", php/"tests/fuzz.php", fuzz_fixture], check=True)
print(f"Проверены эталоны, константы, версия языка и {len(cases)} имён тестов.")


// Извлекает вызовы интерпретатора при выполнении оригинальных тестов TS.
// Сам набор проверок выполняется до записи результатов.
import {createRequire} from 'node:module';
import {readFileSync, writeFileSync, mkdtempSync, rmSync} from 'node:fs';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {join, dirname, resolve} from 'node:path';
import {tmpdir} from 'node:os';
const root = fileURLToPath(new URL('../..',import.meta.url));
const ts = join(root,'ts');
const require = createRequire(join(ts,'package.json'));
const {build} = require('esbuild');
const directory = mkdtempSync(join(tmpdir(),'mslang-reference-'));
const cases = [];
const RealDate = globalThis.Date;
class FixedDate extends RealDate {
    constructor(...args){super(...(args.length?args:[1717243800000]));}
    static now(){return 1717243800000;}
}
const realRandom = Math.random;
try {
    for (const suite of ['tests','bugs','limits']) {
        const path = join(ts,'tests',suite+'.ts');
        const fixture = readFileSync(path,'utf8')
            .replace("import test from 'node:test';", '')
            .replace('return e ? [e.getErrorCode(), e.getSourceLine(), e.getSourceColumn()] : null;', 'return e ? projection([() => e.getErrorCode(), () => e.getSourceLine(), () => e.getSourceColumn()]) : null;')
            .replace("import assert from 'node:assert/strict';", '')
            .replace('function createCodeContext(text: string)', 'function createRawContext(text: string)');
        const harness = readFileSync(new URL('./reference-harness.txt',import.meta.url),'utf8');
        const out = join(directory,suite+'.mjs');
        const groups = [];
        globalThis.recordGroup = group => groups.push(group);
        await build({stdin:{contents:harness+'\n'+fixture,sourcefile:path,resolveDir:dirname(path),loader:'ts'},keepNames:true,platform:'node',bundle:true,format:'esm',outfile:out,define:{'import.meta.url':JSON.stringify(pathToFileURL(path).href)}});
        globalThis.Date=suite==='limits'?RealDate:FixedDate;
        await import(pathToFileURL(out));
        globalThis.Date=RealDate;
        cases.push(...groups.map(group=>({suite,...group})));
    }
    const result = JSON.stringify(cases,null,2)+'\n';
    const target = resolve(root,'rust/tests/reference.json');
    if(process.argv.includes('--check')){
        if(readFileSync(target,'utf8')!==result)throw Error('Набор проверок изменился');
    }else{writeFileSync(target,result);}
} finally {globalThis.Date=RealDate;Math.random=realRandom;rmSync(directory,{recursive:true,force:true});delete globalThis.recordGroup;}

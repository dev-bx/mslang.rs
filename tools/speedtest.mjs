// Run from any directory with the dependencies from ts/package-lock.json installed.
// Each round starts fresh processes and alternates which runtime goes first.
import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join, resolve} from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const file = fileURLToPath(import.meta.url);
const rust = resolve(dirname(file), '..');
const ts = resolve(rust, '../ts');
const modes = process.argv.includes('--parse-ast') ? ['parseAst'] : ['parse', 'full', 'cached'];

function workloads() {
    const bench = readFileSync(join(ts, 'tests/bench.ts'), 'utf8');
    const scripts = Object.fromEntries([...bench.matchAll(/const (\w+) = `([^`]*)`;/g)].map(m => [m[1], m[2]]));
    const cases = [];
    function add(name, source, expected, parse, exec) {
        assert.equal(typeof source, 'string', name);
        const counts = {parse, full: exec, cached: exec, parseAst: parse};
        cases.push({name, source, expected, ...Object.fromEntries(modes.map(mode => [mode, counts[mode]]))});
    }
    add('ARITHMETIC', scripts.ARITHMETIC, 8, 12000, 8000);
    add('COMPLEX_BOOL', scripts.COMPLEX_BOOL, true, 12000, 8000);
    add('HOT_LOOP', scripts.HOT_LOOP, 499500, 6000, 60);
    add('STRING_CONCAT', scripts.STRING_CONCAT, 'x'.repeat(100), 6000, 400);
    add('ARRAY_PUSH', scripts.ARRAY_PUSH, 200, 6000, 180);
    for (const [name, parse, exec] of [
        ['033-pricing-engine', 200, 140],
        ['037-billing-saas', 40, 35],
        ['038-render3d-bmp', 45, 4],
    ]) {
        const path = join(ts, 'tests/scripts', name);
        const source = readFileSync(path + '.msl', 'utf8');
        assert.equal(readFileSync(join(rust, 'tests/scripts', name + '.msl'), 'utf8'), source);
        add(name, source, JSON.parse(readFileSync(path + '.expected', 'utf8')), parse, exec);
    }
    return cases;
}

async function tsWorker(bundle) {
    const {Script} = await import(pathToFileURL(bundle));
    const cases = JSON.parse(readFileSync(0, 'utf8'));
    const results = [];
    for (const c of cases) {
        const parse = () => Script.parseProgram(c.source);
        const parsed = parse();
        const cached = () => parsed.createContext().exec(true);
        assert.equal(cached().value, c.expected, c.name);
        const full = () => parse().createContext().exec(true);
        const operations = {parse, full, cached, parseAst: () => parse().toAst()};
        for (const [mode, run] of Object.entries(operations)) {
            if (!Object.hasOwn(c, mode)) continue;
            let last;
            const warmup = performance.now();
            do { last = run(); } while (performance.now() - warmup < 200);
            const start = performance.now();
            for (let i = 0; i < c[mode]; i++) last = run();
            const ms = (performance.now() - start) / c[mode];
            if (mode === 'parse') assert.equal(last.getKind(), 'program');
            else if (mode === 'parseAst') assert.equal(last.type, 'Program');
            else assert.equal(last.value, c.expected);
            results.push({name: c.name, mode, runs: c[mode], ms});
        }
    }
    writeFileSync(1, JSON.stringify(results) + '\n');
}

function median(values) {
    const sorted = values.slice().sort((a, b) => a - b);
    const mid = Math.floor(sorted.length / 2);
    return (sorted[mid] + sorted[Math.floor((sorted.length - 1) / 2)]) / 2;
}

const exec = promisify(execFile);
async function command(executable, args, {input, ...options} = {}) {
    const running = exec(executable, args, {encoding: 'utf8', ...options});
    running.child.stdin.end(input);
    return (await running).stdout;
}

async function buildWorker(cwd) {
    const build = await command('cargo', ['build', '--release', '--locked', '--example', 'speedtest',
        '--message-format=json'], {cwd});
    const executable = build.trim().split('\n').map(s => JSON.parse(s))
        .find(m => m.target?.name === 'speedtest' && m.executable)?.executable;
    assert.ok(executable, `Cargo did not produce the speedtest executable in ${cwd}`);
    return executable;
}

async function compare(withQuickJS) {
    const cases = workloads();
    const temp = mkdtempSync(join(tmpdir(), 'mslang-speed-'));
    try {
        await command(process.execPath, [join(ts, 'node_modules/vite/bin/vite.js'), 'build', '--outDir', temp], {cwd: ts});
        writeFileSync(join(temp, 'package.json'), '{"type":"module"}');
        const bundle = join(temp, 'mslang.es.js');
        const workers = {TS: [process.execPath, [file, '--ts-worker', bundle]], Rust: [await buildWorker(rust), []]};
        const paired = [['TS', 'Rust'], ['Rust', 'TS']];
        let order = [...paired, ...paired, ...paired];
        if (withQuickJS) {
            const quickjs = resolve(rust, '../rust-quickjs');
            assert.ok(readFileSync(bundle).equals(readFileSync(join(quickjs, 'vendor/mslang.es.js'))),
                'QuickJS must embed the exact ES bundle measured on Node. Run rust-quickjs/tools/sync-bundle.mjs.');
            workers.QuickJS = [await buildWorker(quickjs), []];
            order = [
                ['QuickJS', 'TS', 'Rust'], ['Rust', 'TS', 'QuickJS'], ['TS', 'QuickJS', 'Rust'],
                ['Rust', 'QuickJS', 'TS'], ['TS', 'Rust', 'QuickJS'], ['QuickJS', 'Rust', 'TS'],
            ];
        }
        const results = [];
        for (let round = 0; round < order.length; round++) {
            for (const engine of order[round]) {
                process.stderr.write(`Round ${round + 1}/6: ${engine}\n`);
                const rotate = (round * 3) % cases.length;
                const ordered = [...cases.slice(rotate), ...cases.slice(0, rotate)];
                const [exe, args] = workers[engine];
                const raw = await command(exe, args, {input: JSON.stringify(ordered)});
                const rows = JSON.parse(raw);
                assert.equal(rows.length, cases.length * modes.length);
                results.push({round: round + 1, engine, rows});
            }
        }
        const summary = [];
        for (const {name} of cases) {
            for (const mode of modes) {
                const times = engine => results.filter(r => r.engine === engine)
                    .map(r => r.rows.find(row => row.name === name && row.mode === mode).ms);
                const tsTimes = times('TS'), rustTimes = times('Rust');
                const tsMs = median(tsTimes), rustMs = median(rustTimes);
                const row = {name, mode, tsMs, rustMs, tsOverRust: tsMs / rustMs};
                if (withQuickJS) row.quickJsMs = median(times('QuickJS'));
                summary.push(row);
            }
        }
        writeFileSync(1, JSON.stringify({unit: 'ms/op', rounds: 6, node: process.version,
            rustc: (await command('rustc', ['-V'])).trim(), summary, results}, null, 2) + '\n');
    } finally {
        rmSync(temp, {recursive: true, force: true});
    }
}

if (process.argv[2] === '--ts-worker') await tsWorker(process.argv[3]);
else await compare(process.argv.includes('--quickjs'));

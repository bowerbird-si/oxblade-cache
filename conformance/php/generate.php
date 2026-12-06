<?php

// Runs every case in ../cases through ryangjchandler/blade-cache-directive and writes ../fixtures/<group>.json
// with a provenance header. One PHP process per case: each case gets its own Laravel application, cache
// store and clock. Run through `scripts/kit parity regenerate`, which uses the PHP image pinned in parity.toml.

declare(strict_types=1);

use OxbladeCacheOracle\Oracle;

require __DIR__ . '/vendor/autoload.php';

date_default_timezone_set('UTC');
setlocale(LC_ALL, 'C');
ini_set('precision', '14');
ini_set('serialize_precision', '-1');
ini_set('display_errors', 'stderr');
error_reporting(E_ALL);

const GROUPS = ['render', 'calls', 'directives'];

/** Counts the renders of a body: a template calls tick() and the fixture records the counter. */
function tick(): int
{
    $GLOBALS['ticks'] = ($GLOBALS['ticks'] ?? 0) + 1;

    return $GLOBALS['ticks'];
}

/** Fails the render from inside a template. */
function fail_render(string $message): never
{
    throw new RuntimeException($message);
}

$root = dirname(__DIR__);
$casesOf = static function (string $group): array {
    $json = file_get_contents(dirname(__DIR__) . "/cases/$group.json");

    return json_decode($json, true, flags: JSON_THROW_ON_ERROR)['cases'];
};

if ($argc === 4 && $argv[1] === 'run') {
    echo json_encode(run_case($argv[2], (int) $argv[3]), JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR), "\n";
    exit(0);
}

$installed = json_decode((string) file_get_contents(__DIR__ . '/vendor/composer/installed.json'), true);
$versions = [];
foreach ($installed['packages'] ?? $installed as $package) {
    $versions[$package['name']] = $package['version'];
}
ksort($versions);

$failed = false;
foreach (GROUPS as $group) {
    $cases = $casesOf($group);
    $out = [];
    foreach ($cases as $index => $case) {
        $process = proc_open([PHP_BINARY, __FILE__, 'run', $group, (string) $index], [1 => ['pipe', 'w'], 2 => ['pipe', 'w']], $pipes);
        $stdout = stream_get_contents($pipes[1]);
        $stderr = stream_get_contents($pipes[2]);
        $code = proc_close($process);
        if ($code !== 0) {
            fwrite(STDERR, "$group#{$case['id']}: PHP failed: " . trim($stderr) . "\n");
            $failed = true;
            continue;
        }
        $out[] = json_decode($stdout, true, flags: JSON_THROW_ON_ERROR);
    }
    $fixture = [
        'generated_by' => [
            'generator' => 'conformance/php/generate.php',
            'php' => PHP_VERSION,
            'image' => getenv('OXBLADE_CACHE_ORACLE_IMAGE') ?: null,
            'packages' => $versions,
        ],
        'group' => $group,
        'cases' => $out,
    ];
    file_put_contents("$root/fixtures/$group.json", json_encode($fixture, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR) . "\n");
}
exit($failed ? 1 : 0);


function run_case(string $group, int $index): array
{
    global $casesOf;
    $case = $casesOf($group)[$index];
    $id = $case['id'];
    $store = $case['store'] ?? 'array';
    $app = Oracle::boot($store, []);
    foreach ($case['views'] ?? [] as $name => $source) {
        Oracle::view($name, $source);
    }
    if (isset($case['seed'])) {
        Oracle::seed($case['seed'], $case['seed_seconds'] ?? 3600);
    }
    $recorder = $group === 'calls' ? Oracle::record() : null;
    $steps = [];
    foreach ($case['steps'] ?? [['at' => 0]] as $step) {
        $result = Oracle::step(
            Oracle::viewFile(),
            $case['template'],
            Oracle::data($step['data'] ?? $case['data'] ?? null),
            $step['config'] ?? $case['config'] ?? [],
            $step['at'],
        );
        if ($recorder) {
            $result['calls'] = $recorder->take();
            $result['store'] = $recorder->store()->take();
        }
        $steps[] = $result;
    }
    $expect = $case['expect'] ?? 'ok';
    foreach ($steps as $result) {
        if (($expect === 'error') !== isset($result['error'])) {
            fwrite(STDERR, "$group#$id at {$result['at']}: expected $expect, got " . json_encode($result, JSON_UNESCAPED_SLASHES) . "\n");
            exit(1);
        }
    }

    return ['id' => $id, 'steps' => $steps];
}

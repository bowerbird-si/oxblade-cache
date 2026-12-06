<?php

declare(strict_types=1);

namespace OxbladeCacheOracle;

use Carbon\CarbonInterface;
use DateInterval;
use DateTimeInterface;
use Illuminate\Cache\ArrayStore;
use Illuminate\Cache\Repository;
use Illuminate\Contracts\Cache\Store;
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Contracts\Debug\ExceptionHandler;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Exceptions\Handler;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Schema;
use Illuminate\Support\Facades\View;

/** The Laravel application of one case: the package's directives, one cache store, a frozen clock. */
final class Oracle
{
    public const START = '2026-12-04 10:00:00 UTC';

    private const PREFIX = 'oxblade_cache_';

    /** The temporary directory of the current application, to strip from messages. */
    private static ?string $work = null;

    private function __construct()
    {
    }

    /**
     * Boots an application whose default cache store is `$store`: `array`, `database` or `file`.
     *
     * @param  array{enabled?: bool, ttl?: mixed}  $config  the package's configuration
     */
    public static function boot(string $store, array $config): Application
    {
        $work = sys_get_temp_dir() . '/oxblade-cache-' . bin2hex(random_bytes(6));
        mkdir($work . '/views', 0700, true);
        mkdir($work . '/cache', 0700, true);
        self::$work = $work;
        register_shutdown_function(static function () use ($work): void {
            $files = new \RecursiveIteratorIterator(
                new \RecursiveDirectoryIterator($work, \FilesystemIterator::SKIP_DOTS),
                \RecursiveIteratorIterator::CHILD_FIRST,
            );
            foreach ($files as $file) {
                $file->isDir() ? rmdir($file->getPathname()) : unlink($file->getPathname());
            }
            rmdir($work);
        });

        // The package registers its directives while the providers boot, so the compiled-path must be right first.
        putenv("VIEW_COMPILED_PATH={$work}/views");
        $_ENV['VIEW_COMPILED_PATH'] = "{$work}/views";

        $app = Application::configure(basePath: __DIR__ . '/..')->create();
        $app->useBootstrapPath($work);
        $app->singleton(ExceptionHandler::class, Handler::class);
        $app->make(Kernel::class)->bootstrap();

        config([
            'app.debug' => false,
            'app.timezone' => 'UTC',
            'view.paths' => [],
            'cache.default' => $store,
            'cache.prefix' => self::PREFIX,
            'cache.stores.file.path' => $work . '/cache/data',
            'cache.stores.database' => [
                'driver' => 'database',
                'connection' => 'oracle',
                'table' => 'cache',
                'lock_table' => 'cache_locks',
                'lock_connection' => null,
            ],
            'database.connections.oracle' => [
                'driver' => 'sqlite',
                'database' => ':memory:',
                'prefix' => '',
                'foreign_key_constraints' => false,
            ],
            'logging.default' => 'null',
        ]);

        if ($store === 'database') {
            Schema::connection('oracle')->create('cache', function ($table): void {
                $table->string('key')->primary();
                $table->mediumText('value');
                $table->integer('expiration');
            });
        }

        self::configure($config);

        return $app;
    }

    /** Writes entries before the first step, as an application or an earlier deploy would have. */
    public static function seed(array $entries, int $seconds = 3600): void
    {
        foreach ($entries as $key => $value) {
            if ($seconds === 0) {
                Cache::forever((string) $key, $value);
            } else {
                Cache::put((string) $key, $value, $seconds);
            }
        }
    }

    /** Writes a view the template can `@include`, under this application's view path. */
    public static function view(string $name, string $source): void
    {
        static $added = false;
        if (! $added) {
            View::addLocation(self::$work);
            $added = true;
        }
        file_put_contents(self::$work . '/' . $name . '.blade.php', $source);
    }

    /** The file the case's template is written to before each step. */
    public static function viewFile(): string
    {
        return self::$work . '/view.blade.php';
    }

    /** @param  array{enabled?: bool, ttl?: mixed}  $config */
    public static function configure(array $config): void
    {
        config([
            'blade-cache-directive.enabled' => $config['enabled'] ?? true,
            'blade-cache-directive.ttl' => $config['ttl'] ?? 3600,
        ]);
    }

    /** Moves the frozen clock to the case's start plus `$seconds`. */
    public static function freeze(int $seconds): void
    {
        $now = Carbon::parse(self::START, 'UTC')->addSeconds($seconds);
        Carbon::setTestNow($now);
        \Carbon\CarbonImmutable::setTestNow($now);
    }

    /** Replaces the cache facade's root with repositories that record what the package does. */
    public static function record(): RecordingRepository
    {
        $repository = new RecordingRepository(new RecordingStore(new ArrayStore));
        Cache::swap($repository);

        return $repository;
    }

    /**
     * Renders the template once and describes what happened.
     *
     * Warnings are recorded and then handed to Laravel's handler, which turns them into exceptions, as in an
     * application. A leaked output buffer is counted and closed, so it cannot swallow the next output.
     *
     * @param  array{enabled?: bool, ttl?: mixed}  $config  the package's configuration for this render
     * @return array{at: int, out?: string, error?: array{class: string, message: string}, warnings: list<string>, buffers: int, ticks: int}
     */
    public static function step(string $file, string $template, array $data, array $config, int $at): array
    {
        self::configure($config);
        self::freeze($at);
        file_put_contents($file, $template);
        $baseline = ob_get_level();
        $warnings = [];
        $handler = null;
        $handler = set_error_handler(static function (int $level, string $message, string $file, int $line) use (&$warnings, &$handler): mixed {
            $warnings[] = self::normalize($message);

            return $handler === null ? false : $handler($level, $message, $file, $line);
        });
        $result = ['at' => $at];
        try {
            $result['out'] = self::normalize(View::file($file, $data)->render());
        } catch (Throwable $error) {
            $result['error'] = [
                'class' => get_class($error),
                'message' => self::normalize($error->getMessage()),
            ];
        }
        restore_error_handler();
        $result['warnings'] = $warnings;
        $result['buffers'] = ob_get_level() - $baseline;
        while (ob_get_level() > $baseline) {
            ob_end_clean();
        }
        $result['ticks'] = $GLOBALS['ticks'] ?? 0;

        return $result;
    }

    /** Replaces this application's temporary directory with a placeholder. */
    public static function normalize(string $text): string
    {
        return str_replace(self::$work ?? '', '{work}', $text);
    }

    /**
     * Describes a value the way the fixtures record it: its PHP type and a printable form.
     */
    public static function typed(mixed $value): mixed
    {
        if ($value === null) {
            return ['t' => 'null'];
        }
        if (is_bool($value)) {
            return ['t' => 'bool', 'v' => $value];
        }
        if (is_int($value)) {
            return ['t' => 'int', 'v' => $value];
        }
        if (is_float($value)) {
            if (is_nan($value)) {
                return ['t' => 'float', 'v' => 'NaN'];
            }

            return ['t' => 'float', 'v' => $value === INF ? 'INF' : ($value === -INF ? '-INF' : $value)];
        }
        if (is_string($value)) {
            return ['t' => 'string', 'v' => $value];
        }
        if ($value instanceof DateTimeInterface) {
            return ['t' => 'datetime', 'v' => $value->format('Y-m-d\TH:i:s.uP')];
        }
        if ($value instanceof DateInterval) {
            if ($value instanceof CarbonInterface) {
                return ['t' => 'interval', 'v' => $value->spec()];
            }

            return ['t' => 'interval', 'v' => $value->format('P%yY%mM%dDT%hH%iM%sS')];
        }
        if (is_array($value)) {
            return ['t' => 'array', 'v' => array_values(array_map(self::typed(...), $value))];
        }

        return ['t' => 'object'];
    }

    /** The data of a step: JSON objects become the arrays a Blade template reads. */
    public static function data(mixed $json): array
    {
        if (! is_array($json)) {
            return [];
        }

        return array_map(self::data(...), $json);
    }
}

<?php

declare(strict_types=1);

namespace OxbladeCacheOracle;

use Illuminate\Cache\ArrayStore;
use Illuminate\Cache\Repository;

/** The package's calls to the cache, as the facade receives them. */
final class RecordingRepository extends Repository
{
    /** @var list<array<string, mixed>> */
    public array $calls = [];

    private bool $insideHas = false;

    public function has($key): bool
    {
        $this->calls[] = ['via' => 'directive', 'fn' => 'has', 'key' => Oracle::typed($key)];
        $this->insideHas = true;

        try {
            return parent::has($key);
        } finally {
            $this->insideHas = false;
        }
    }

    public function get($key, $default = null): mixed
    {
        $value = parent::get($key, $default);
        $this->calls[] = [
            'via' => $this->insideHas ? 'has' : 'directive',
            'fn' => 'get',
            'key' => is_array($key) ? Oracle::typed($key) : Oracle::typed($key),
            'found' => $value !== null,
        ];

        return $value;
    }

    public function put($key, $value, $ttl = null): bool
    {
        $this->calls[] = [
            'via' => 'directive',
            'fn' => 'put',
            'key' => is_array($key) ? Oracle::typed($key) : Oracle::typed($key),
            'ttl' => Oracle::typed($ttl),
            'value' => is_string($value) ? $value : Oracle::typed($value),
        ];

        return parent::put($key, $value, $ttl);
    }

    /** The package's calls since the last read. */
    public function take(): array
    {
        $calls = $this->calls;
        $this->calls = [];

        return $calls;
    }
}

/** What the repository does with them: the operations the backend receives, TTL already resolved. */
final class RecordingStore extends ArrayStore
{
    /** @var list<array<string, mixed>> */
    public array $operations = [];

    public function get($key)
    {
        $this->operations[] = ['fn' => 'get', 'key' => $key];

        return parent::get($key);
    }

    public function put($key, $value, $seconds)
    {
        $this->operations[] = ['fn' => 'put', 'key' => $key, 'seconds' => $seconds];

        return parent::put($key, $value, $seconds);
    }

    public function forever($key, $value)
    {
        $this->operations[] = ['fn' => 'forever', 'key' => $key];

        return parent::forever($key, $value);
    }

    public function forget($key)
    {
        $this->operations[] = ['fn' => 'forget', 'key' => $key];

        return parent::forget($key);
    }

    /** The operations since the last read. */
    public function take(): array
    {
        $operations = $this->operations;
        $this->operations = [];

        return $operations;
    }
}

<?php

declare(strict_types=1);

namespace OxbladeCacheOracle;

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
            'key' => Oracle::typed($key),
            'found' => $value !== null,
        ];

        return $value;
    }

    public function put($key, $value, $ttl = null): bool
    {
        $this->calls[] = [
            'via' => 'directive',
            'fn' => 'put',
            'key' => Oracle::typed($key),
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

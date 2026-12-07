<?php

declare(strict_types=1);

namespace OxbladeCacheOracle;

use Illuminate\Cache\ArrayStore;

/** What the repository does with a call: the operation the backend receives, its TTL already resolved. */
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

/** Coalesce identical lookups, evict failures and keep the last few successful responses briefly. */
export class RequestCache<T> {
  private entries = new Map<string, { expires: number; promise: Promise<T> }>();
  private readonly limit: number;
  private readonly ttl: number;

  constructor(limit: number, ttl: number) {
    this.limit = limit;
    this.ttl = ttl;
  }

  get(key: string, fetch: () => Promise<T>, refresh = false): Promise<T> {
    const current = this.entries.get(key);
    if (!refresh && current && current.expires > Date.now()) return current.promise;
    this.entries.delete(key);
    const entry = { expires: Infinity, promise: fetch() };
    this.entries.set(key, entry);
    if (this.entries.size > this.limit) this.entries.delete(this.entries.keys().next().value!);
    entry.promise.then(
      () => { entry.expires = Date.now() + this.ttl; },
      () => { if (this.entries.get(key) === entry) this.entries.delete(key); },
    );
    return entry.promise;
  }
}

/**
 * Typed client for the Kairo Cloud API (services/api).
 *
 * M7 replaces the hand-written part below with code generated from the
 * OpenAPI spec (`schemas/openapi.yaml`, produced by the API with utoipa).
 */

export interface Health {
  status: 'ok';
  version: string;
}

export class KairoApi {
  constructor(
    private readonly baseUrl: string,
    private readonly token?: string,
  ) {}

  private async get<T>(path: string): Promise<T> {
    const res = await fetch(`${this.baseUrl.replace(/\/$/, '')}${path}`, {
      headers: this.token ? { authorization: `Bearer ${this.token}` } : {},
    });
    if (!res.ok) throw new Error(`${path}: HTTP ${res.status}`);
    return (await res.json()) as T;
  }

  /** Is the API up? */
  health(): Promise<Health> {
    return this.get<Health>('/healthz');
  }
}

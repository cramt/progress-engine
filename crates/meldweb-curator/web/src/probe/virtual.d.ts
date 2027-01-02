// What vite.config.ts's gitaxianProbe plugin resolves `virtual:gitaxian-probe`
// to: Gitaxian Probe's JavaScript API (crates/gitaxian-probe/bindgen) in every
// site build and in `MELDWEB_PROBE=1 pnpm dev`, and `null` in plain `pnpm dev`
// and in tests.
declare module "virtual:gitaxian-probe" {
  export interface ScannerHandle {
    /** Delver X's build string. */
    readonly version: string;
    /** JSON: `Found[]`, see ../probe/scanner.ts. */
    scan(rgba: Uint8Array, width: number, height: number): Promise<string>;
    /** JSON: `Seen[]`, see ../probe/scanner.ts. */
    watch(
      rgba: Uint8Array,
      width: number,
      height: number,
      first: boolean,
    ): Promise<string>;
    close(): void;
  }
  /** The hash reader (crates/gitaxian-probe/bindgen/src/hash.rs): synchronous, so run it in a worker. */
  export interface HashReaderHandle {
    readonly printings: number;
    /** Seconds since 1970. */
    readonly built: number;
    forget(): void;
    /** JSON: `HashRead`, see ../probe/hash.ts. */
    read(
      rgba: Uint8Array,
      width: number,
      height: number,
      rememberedSet?: string | null,
    ): string;
  }
  const probe: {
    init(): Promise<unknown>;
    HashReader: new (index: Uint8Array) => HashReaderHandle;
    /** Where the hash reader's index is served, or null when this build has none. */
    hashIndex: string | null;
    Scanner: {
      open(
        base: string,
        tier: "alpha" | "lambda" | "gamma",
        onProgress?: (stage: string, percent: number, message: string) => void,
        files?: Record<string, string>,
      ): Promise<ScannerHandle>;
    };
    base: string;
    /** Each of Delver X's engine files and every tier's model, by name: `/gitaxian-probe/<sha256>/<name>`. */
    files: Record<string, string>;
  } | null;
  export default probe;
}

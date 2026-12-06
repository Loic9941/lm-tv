/**
 * Stub Tauri minimal pour les tests unitaires (Karma / navigateur simple).
 *
 * L'application cible Tauri 2 : tout le IPC passe par `window.__TAURI_INTERNALS__`
 * (invoke, transformCallback, convertFileSrc...). Ce global n'existe pas dans un
 * navigateur classique, donc les services et composants qui appellent Tauri à
 * l'initialisation (MemoryService, HomeComponent, SettingsComponent, ...)
 * lèvent une erreur dans les specs.
 *
 * Importer ce module installe un stub idempotent qui renvoie des valeurs par
 * défaut plausibles pour les commandes utilisées pendant l'init des composants
 * et services. Les commandes non listées renvoient `null`.
 */

interface TauriInternals {
  invoke(cmd: string, args?: unknown, options?: unknown): Promise<unknown>;
  transformCallback(callback: (...args: unknown[]) => void, once?: boolean): number;
  unregisterCallback(id: number): void;
  convertFileSrc(filePath: string, protocol?: string): string;
  metadata: {
    currentWindow: { label: string };
    currentWebview: { label: string };
  };
}

/** Valeurs par défaut des commandes Tauri appelées pendant l'initialisation. */
const DEFAULT_RESULTS: Record<string, unknown> = {
  is_container: false,
  get_settings: {},
  get_sources: [],
  get_epg_ids: [],
  get_all_expiries: {},
  get_network_info: { local_ips: ['127.0.0.1'] },
  'plugin:event|listen': 1,
};

let installed = false;

export function installTauriStub(): void {
  if (installed) return;
  installed = true;

  const callbacks = new Map<number, (...args: unknown[]) => void>();

  const internals: TauriInternals = {
    invoke(cmd: string): Promise<unknown> {
      return Promise.resolve(cmd in DEFAULT_RESULTS ? DEFAULT_RESULTS[cmd] : null);
    },
    transformCallback(callback: (...args: unknown[]) => void, once = false): number {
      const id = callbacks.size + 1;
      callbacks.set(
        id,
        once
          ? (...args: unknown[]) => {
              callback(...args);
              internals.unregisterCallback(id);
            }
          : callback,
      );
      return id;
    },
    unregisterCallback(id: number): void {
      callbacks.delete(id);
    },
    convertFileSrc(filePath: string): string {
      return filePath;
    },
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { label: 'main' },
    },
  };

  (window as unknown as { __TAURI_INTERNALS__: TauriInternals }).__TAURI_INTERNALS__ = internals;
}

// Installation automatique à l'import : les specs font simplement
// `import '<chemin>/testing/tauri-stub';`.
installTauriStub();
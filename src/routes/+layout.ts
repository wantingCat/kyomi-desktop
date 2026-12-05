export const ssr = false;

export async function load() {
  if (import.meta.env.DEV && typeof window !== "undefined" && !("__TAURI_INTERNALS__" in window)) {
    (window as unknown as { __KYOMI_PREVIEW__?: boolean }).__KYOMI_PREVIEW__ = true;
    (await import("$lib/dev/mock")).installMock();
  }
  return {};
}

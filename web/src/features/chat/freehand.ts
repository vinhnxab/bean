const storageKey = "bean.voice.freehand";

export function isFreehandEnabled(): boolean {
  return window.localStorage.getItem(storageKey) === "1";
}

export function setFreehandEnabled(enabled: boolean): void {
  window.localStorage.setItem(storageKey, enabled ? "1" : "0");
}

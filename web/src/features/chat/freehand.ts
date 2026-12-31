import { useSyncExternalStore } from "react";

const storageKey = "bean.voice.freehand";
const eventName = "bean:freehand-change";

export function isFreehandEnabled(): boolean {
  return window.localStorage.getItem(storageKey) === "1";
}

export function setFreehandEnabled(enabled: boolean): void {
  window.localStorage.setItem(storageKey, enabled ? "1" : "0");
  window.dispatchEvent(new Event(eventName));
}

function subscribe(listener: () => void): () => void {
  window.addEventListener(eventName, listener);
  window.addEventListener("storage", listener);
  return () => {
    window.removeEventListener(eventName, listener);
    window.removeEventListener("storage", listener);
  };
}

export function useFreehandEnabled(): boolean {
  return useSyncExternalStore(subscribe, isFreehandEnabled, () => false);
}

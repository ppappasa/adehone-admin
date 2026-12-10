import { useCallback, useEffect, useRef } from "react";
import { ApiClientError, type AdminApiClient, type AdminSessionResponse } from "./api-client";

/** What counts as using the console (ADR-0023). Only while the tab is shown. */
export const ACTIVITY_EVENTS = [
  "pointerdown",
  "pointermove",
  "keydown",
  "wheel",
  "scroll",
  "touchstart",
] as const;

/** The console extends the session at most this often while the administrator is active. */
export const EXTEND_INTERVAL_MS = 60_000;
/** How long to wait before asking again when the server could not be reached. */
const RETRY_MS = 30_000;
/**
 * The longest the console goes without asking. The account may shorten its timeout in another
 * browser, or an administrator may end its sessions, and the screen must not outlive that by much.
 */
export const MAX_WAIT_MS = 5 * 60_000;

/**
 * Signs the console out once the session has gone unused for the account's idle timeout.
 *
 * Using the screen (clicking, typing, scrolling, moving the pointer) restarts the timeout: the
 * first use extends the session at once and later use within the same minute extends it once
 * more at the end of that minute, so the last use is never lost. When the time runs out the
 * console asks the server rather than signing out on its own, because another tab or an ordinary
 * request may have kept the session alive; only a session the server ended signs the console out.
 *
 * Returns a function that takes a session the server just reported, such as after the account
 * changed its idle timeout, so the count starts anew from it.
 */
export function useIdleSignOut(
  api: AdminApiClient,
  enabled: boolean,
  onExpired: () => void
) {
  const expiredRef = useRef(onExpired);
  expiredRef.current = onExpired;
  const applyRef = useRef<(res: AdminSessionResponse) => void>(() => {});

  useEffect(() => {
    if (!enabled) return;
    let stopped = false;
    let deadline: ReturnType<typeof setTimeout> | undefined;
    let trailing: ReturnType<typeof setTimeout> | undefined;
    let lastExtend = Number.NEGATIVE_INFINITY;

    const wait = (ms: number) => {
      clearTimeout(deadline);
      deadline = setTimeout(check, Math.min(Math.max(0, ms), MAX_WAIT_MS));
    };

    const expire = () => {
      if (stopped) return;
      stopped = true;
      clearTimeout(deadline);
      clearTimeout(trailing);
      expiredRef.current();
    };

    const apply = (res: AdminSessionResponse) => {
      if (stopped) return;
      if (res.remainingSeconds <= 0) expire();
      else wait(res.remainingSeconds * 1000);
    };
    applyRef.current = apply;

    const failed = (e: unknown) => {
      if (stopped) return;
      // `403` means no administrator permission is left at all.
      if (e instanceof ApiClientError && (e.status === 401 || e.status === 403)) expire();
      else wait(RETRY_MS);
    };

    function check() {
      if (!stopped) api.getSession().then(apply, failed);
    }

    const extend = () => {
      trailing = undefined;
      if (stopped) return;
      lastExtend = Date.now();
      api.extendSession().then(apply, failed);
    };

    const onActivity = () => {
      if (stopped || document.visibilityState === "hidden" || trailing !== undefined) return;
      const since = Date.now() - lastExtend;
      if (since >= EXTEND_INTERVAL_MS) extend();
      else trailing = setTimeout(extend, EXTEND_INTERVAL_MS - since);
    };

    // A sleeping computer delays timers; coming back to the tab asks again.
    const onVisible = () => {
      if (document.visibilityState === "visible") check();
    };

    const options = { capture: true, passive: true };
    for (const type of ACTIVITY_EVENTS) window.addEventListener(type, onActivity, options);
    document.addEventListener("visibilitychange", onVisible);
    check();

    return () => {
      stopped = true;
      applyRef.current = () => {};
      clearTimeout(deadline);
      clearTimeout(trailing);
      for (const type of ACTIVITY_EVENTS) window.removeEventListener(type, onActivity, options);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [api, enabled]);

  return useCallback((res: AdminSessionResponse) => applyRef.current(res), []);
}

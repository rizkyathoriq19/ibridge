
import {
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import type { UnlistenFn } from "@tauri-apps/api/event";

type LiveState<T> = {
  snapshot: T | null;
  sampledAt: number;
  error: string;
};

export function useLiveSnapshot<T>(
  command: string,
  event: string,
  fallbackMs: number,
) {
  const [state, setState] = useState<LiveState<T>>({
    snapshot: null,
    sampledAt: 0,
    error: "",
  });

  const refreshRef = useRef<() => void>(() => {});

  const refresh = useCallback(() => {
    refreshRef.current();
  }, []);

  useEffect(() => {
    let disposed = false;
    let running = false;
    let pending = false;

    let unlisten: UnlistenFn | undefined;

    function request() {
      if (disposed) return;

      if (running) {
        pending = true;
        return;
      }

      running = true;

      void load();
    }

    async function load() {
      try {
        const snapshot = await invoke<T>(command);

        if (!disposed) {
          setState({
            snapshot,
            sampledAt: performance.now(),
            error: "",
          });
        }
      } catch (err) {
        if (!disposed) {
          setState({
            snapshot: null,
            sampledAt: performance.now(),
            error: String(err),
          });
        }
      } finally {
        running = false;

        if (pending && !disposed) {
          pending = false;
          request();
        }
      }
    }

    async function subscribe() {
      try {
        const stop = await listen(event, () => {
          request();
        });

        if (disposed) {
          stop();
          return;
        }

        unlisten = stop;
      } catch (err) {
        console.warn(
          `[iBridge] ${event}:`,
          err,
        );
      }

      request();
    }

    refreshRef.current = request;

    const timer = window.setInterval(
      request,
      fallbackMs,
    );

    request();
    void subscribe();

    return () => {
      disposed = true;

      window.clearInterval(timer);

      unlisten?.();

      refreshRef.current = () => {};
    };
  }, [command, event, fallbackMs]);

  return {
    ...state,
    refresh,
  };
}


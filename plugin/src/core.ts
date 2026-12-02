// The Rust core, compiled to WebAssembly and inlined into main.js.
import bytes from "./wasm-gen/core_bg.wasm";
import * as wasm from "./wasm-gen/core.js";

let ready = false;

function init(): typeof wasm {
  if (!ready) {
    wasm.initSync({ module: bytes });
    ready = true;
  }
  return wasm;
}

export interface ProfileInfo {
  author: string;
  heading: string;
  dayCallout: string;
  messageCallout: string;
  inbox: string;
  taskField: string;
  taskStates: { id: string; label: string }[];
  noteSource: string;
  taskSource: string;
}

export const core = {
  loadProfile(toml: string): ProfileInfo {
    return JSON.parse(init().loadProfile(toml)) as ProfileInfo;
  },
  addBubble(toml: string, note: string, at: string, text: string, source: string): string {
    return init().addBubble(toml, note, at, text, source, false);
  },
  noteToBubbles(
    toml: string,
    note: string,
    at: string,
    source: string,
    lines: [number, number] | null,
  ): { note: string; count: number } {
    const [from, to] = lines ?? [-1, -1];
    return JSON.parse(init().noteToBubbles(toml, note, at, source, from, to)) as {
      note: string;
      count: number;
    };
  },
  planCapture(
    toml: string,
    task: boolean,
    text: string,
    at: string,
    taken: string[],
  ): { path: string; content: string } {
    return JSON.parse(init().planCapture(toml, task, text, at, taken)) as {
      path: string;
      content: string;
    };
  },
};

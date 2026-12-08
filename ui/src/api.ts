import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type {
  Hsv,
  MomentName,
  Section,
  Selection,
  Settings,
  Status,
  StripStatus,
  UiCommand,
} from "./wire";

import type { Section, Selection, Settings, Status, UiCommand } from "./wire";

export const api = {
  getStatus: (): Promise<Status> => invoke("get_status"),
  getSettings: (): Promise<Settings> => invoke("get_settings"),
  saveSettings: (settings: Settings): Promise<Settings> => invoke("save_settings", { settings }),
  uiCommand: (cmd: UiCommand): Promise<void> => invoke("ui_command", { cmd }),
  /** Steps the active set by -1 or 1 (wraps); resolves to the new selection. */
  selectSet: (delta: -1 | 1): Promise<Selection> => invoke("select_set", { delta }),
  selectPalette: (delta: -1 | 1): Promise<Selection> => invoke("select_palette", { delta }),
  /** Tells the backend whether the popover is on screen: the engine publishes status only then. */
  popoverVisible: (visible: boolean): Promise<void> => invoke("popover_visible", { visible }),
  quit: (): Promise<void> => invoke("quit"),
  /** Opens (or focuses) the editor window on a section. */
  openEditor: (section: Section): Promise<void> => invoke("open_editor", { section }),
  setWindowHeight: (height: number): Promise<void> =>
    getCurrentWindow().setSize(new LogicalSize(340, height)),
  /** The backend pushes the whole status on every change, only while the popover is visible (event `status`). */
  onStatus: (cb: (status: Status) => void): Promise<UnlistenFn> =>
    listen<Status>("status", (e) => cb(e.payload)),
};

import { backend } from "./ipc";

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
  getStatus: (): Promise<Status> => backend.invoke("get_status", {}),
  getSettings: (): Promise<Settings> => backend.invoke("get_settings", {}),
  /** Saves only the named fields; resolves to the stored settings. */
  patchSettings: (patch: Partial<Settings>): Promise<Settings> =>
    backend.invoke("patch_settings", { patch }),
  uiCommand: (cmd: UiCommand): Promise<void> => backend.invoke("ui_command", { cmd }),
  /** Steps the active set by -1 or 1 (wraps); resolves to the new selection. */
  selectSet: (delta: -1 | 1): Promise<Selection> => backend.invoke("select_set", { delta }),
  selectPalette: (delta: -1 | 1): Promise<Selection> => backend.invoke("select_palette", { delta }),
  /** Tells the backend whether the popover is on screen: the engine publishes status only then. */
  popoverVisible: (visible: boolean): Promise<void> =>
    backend.invoke("popover_visible", { visible }),
  quit: (): Promise<void> => backend.invoke("quit", {}),
  /** Opens (or focuses) the editor window on a section. */
  openEditor: (section: Section): Promise<void> => backend.invoke("open_editor", { section }),
  setWindowHeight: (height: number): Promise<void> => backend.resizeWindow(height),
  /** The backend pushes the whole status on every change, only while the popover is visible (event `status`). */
  onStatus: (cb: (status: Status) => void): Promise<() => void> => backend.listen("status", cb),
};

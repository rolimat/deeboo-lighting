import { expect, it, vi } from "vitest";

import { api } from "./api";
import { useFake } from "./fake/vitest";
import { fitWindow } from "./fit-window";

useFake(api);

it("reports_height_changes", () => {
  let cb: ResizeObserverCallback = () => {};
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(c: ResizeObserverCallback) {
        cb = c;
      }
      observe() {}
    },
  );
  fitWindow(document.body);
  cb([{ borderBoxSize: [{ blockSize: 321.4 }] } as unknown as ResizeObserverEntry], {} as never);
  expect(api.setWindowHeight).toHaveBeenCalledWith(322);
});

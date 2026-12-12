import { afterEach, beforeEach, expect, it } from "vitest";
import { api } from "../api";
import { useFake } from "../../fake/vitest";
import { answerFlushRequests, onFlush } from "./flush";

const f = useFake(api);

let stop: () => void;
beforeEach(async () => {
  stop = answerFlushRequests();
  await new Promise((r) => setTimeout(r)); // the listener is registered
});
afterEach(() => stop());

it("answers_when_nothing_is_registered", async () => {
  await f.fake.requestClose();
  expect(f.fake.calls("editor_flushed")).toHaveLength(1);
  expect(f.fake.performed).toEqual(["close"]);
});

it("runs_every_registered_callback_before_the_answer", async () => {
  const answersSeen: number[] = [];
  const off = [
    onFlush(async () => void answersSeen.push(f.fake.calls("editor_flushed").length)),
    onFlush(async () => void answersSeen.push(f.fake.calls("editor_flushed").length)),
  ];
  await f.fake.requestClose();
  expect(answersSeen).toEqual([0, 0]);
  expect(f.fake.calls("editor_flushed")).toHaveLength(1);
  off.forEach((o) => o());
});

it("waits_for_a_slow_callback_before_answering", async () => {
  let release = () => {};
  const off = onFlush(() => new Promise<void>((r) => (release = r)));
  let closed = false;
  void f.fake.requestClose().then(() => (closed = true));
  await new Promise((r) => setTimeout(r));
  expect(closed).toBe(false);
  expect(f.fake.calls("editor_flushed")).toHaveLength(0);
  release();
  await new Promise((r) => setTimeout(r));
  expect(closed).toBe(true);
  off();
});

it("a_rejected_or_throwing_callback_stops_neither_the_others_nor_the_answer", async () => {
  const ran: string[] = [];
  const off = [
    onFlush(() => Promise.reject(new Error("disk full"))),
    onFlush(() => {
      throw new Error("sync");
    }),
    onFlush(async () => void ran.push("last")),
  ];
  await f.fake.requestClose();
  expect(ran).toEqual(["last"]);
  expect(f.fake.calls("editor_flushed")).toHaveLength(1);
  off.forEach((o) => o());
});

it("a_field_still_being_typed_in_is_committed_before_the_callbacks_run", async () => {
  // WebKit fires `change` on blur, so a value typed but not yet committed reaches its handler first.
  const input = document.body.appendChild(document.createElement("input"));
  input.focus();
  const order: string[] = [];
  input.addEventListener("blur", () => order.push("blur"));
  const off = onFlush(() => void order.push("flush"));
  await f.fake.requestClose();
  expect(order).toEqual(["blur", "flush"]);
  off();
  input.remove();
});

it("an_unregistered_callback_is_not_called", async () => {
  let calls = 0;
  onFlush(async () => void calls++)();
  await f.fake.requestClose();
  expect(calls).toBe(0);
});

it("a_rejected_answer_does_not_throw", async () => {
  f.fake.on("editor_flushed", () => Promise.reject("gone"));
  await Promise.race([f.fake.requestClose(), new Promise((r) => setTimeout(r, 50))]);
  expect(f.fake.calls("editor_flushed")).toHaveLength(1);
});

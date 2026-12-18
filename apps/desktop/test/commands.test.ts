import assert from "node:assert/strict";
import { test } from "node:test";

import { message } from "../src/commands.ts";

test("errors from Tauri (strings) and from the bridge (Error) read the same", () => {
  assert.equal(message("wrong password"), "wrong password");
  assert.equal(message(new Error("the wallet is locked")), "the wallet is locked");
});

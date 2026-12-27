import assert from "node:assert/strict";
import test from "node:test";
import {
  acceptsTaskInput, dynamicOptionInputs, hasFeature, supportsAccountEditor,
  supportsTransformSettings, usesDevicePicker, type ConfigSchema,
} from "../src/form-values.ts";

const legacy: ConfigSchema = {
  id: "lazycat",
  config_schema: {
    "x-anser-ui": { account_editor: { fields: [] }, persistent_settings: true, task_input: "none" },
    properties: { model: { "x-anser-ui": { dynamic_options: { fields: ["server_url"] } } } },
  },
};

test("older servers retain schema-based behavior", () => {
  assert.ok(supportsAccountEditor(legacy));
  assert.ok(supportsTransformSettings(legacy));
  assert.ok(usesDevicePicker(legacy));
  assert.ok(!acceptsTaskInput(legacy));
  assert.deepEqual(dynamicOptionInputs(legacy, { server_url: "test" }), { model: { server_url: "test" } });
});

test("only declared V2 capabilities enable features, even when annotations disagree", () => {
  const plugin: ConfigSchema = { ...legacy, protocol_version: 2, features: ["run", "task_input"] };
  assert.ok(acceptsTaskInput(plugin));
  assert.ok(!supportsAccountEditor(plugin));
  assert.ok(!supportsTransformSettings(plugin));
  assert.ok(!usesDevicePicker(plugin));
  assert.deepEqual(dynamicOptionInputs(plugin, { server_url: "test" }), {});
  assert.ok(!hasFeature({ ...plugin, protocol_version: 3 }, "run"));
  assert.ok(!hasFeature({ ...plugin, features: undefined }, "run"));
});

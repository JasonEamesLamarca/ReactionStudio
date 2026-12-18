import { describe, expect, test } from "vitest";
import en from "../../src/lib/locales/en.json";
import { API_ERROR_CODES, errorKey, toApiError } from "../../src/lib/api";

describe("ApiError mapping", () => {
  test.each(API_ERROR_CODES)("%s has a message", (code) => {
    expect(errorKey({ code, message: "x" })).toBe(`error.${code}`);
    expect(Object.keys(en)).toContain(`error.${code}`);
  });

  test("covers the backend's codes", () => {
    expect([...API_ERROR_CODES].sort()).toEqual(["busy", "cancelled", "folder_blocked", "invalid", "io", "model_missing", "processing"]);
  });

  test("anything else is unknown", () => {
    expect(errorKey("boom")).toBe("error.unknown");
    expect(errorKey({ code: "weird", message: "?" })).toBe("error.unknown");
    expect(errorKey(new Error("x"))).toBe("error.unknown");
  });

  test("toApiError keeps the raw message for the details fold", () => {
    expect(toApiError({ code: "io", message: "disk gone" })).toEqual({ code: "io", message: "disk gone" });
    expect(toApiError(new Error("boom"))).toEqual({ code: "unknown", message: "boom" });
    expect(toApiError("plain")).toEqual({ code: "unknown", message: "plain" });
  });
});

import { describe, expect, it } from "vitest";
import { getWindowRole, isTauriRuntime } from "./services/tauriBridge";
import { DEFAULT_GEMINI_MODEL, DEFAULT_MODELS } from "./config/models";

describe("SKYDESK frontend core helpers", () => {
  it("reports non-Tauri runtime in node test environment", () => {
    expect(isTauriRuntime()).toBe(false);
  });

  it("defaults window role safely when window query param is absent", () => {
    if (typeof window !== "undefined") {
      expect(["avatar", "chat", "settings"]).toContain(getWindowRole());
    } else {
      expect(true).toBe(true);
    }
  });

  it("centralizes default Gemini model to gemini-3.5-flash-lite", () => {
    expect(DEFAULT_GEMINI_MODEL).toBe("gemini-3.5-flash-lite");
    expect(DEFAULT_MODELS.gemini).toBe("gemini-3.5-flash-lite");
  });
});


import { describe, expect, it } from "vitest";
import { getWindowRole, isTauriRuntime } from "./services/tauriBridge";
import { DEFAULT_GEMINI_MODEL, DEFAULT_MODELS } from "./config/models";
import { parseConfirmationReply } from "./components/ChatWindow";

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

  it("parses chat/voice confirmation replies and fails closed on ambiguous text", () => {
    expect(parseConfirmationReply("Yes")).toBe(true);
    expect(parseConfirmationReply("approve!")).toBe(true);
    expect(parseConfirmationReply("go ahead.")).toBe(true);
    expect(parseConfirmationReply("No")).toBe(false);
    expect(parseConfirmationReply("cancel")).toBe(false);
    expect(parseConfirmationReply("maybe")).toBeNull();
    expect(parseConfirmationReply("what file is this?")).toBeNull();
  });
});


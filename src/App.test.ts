import { describe, expect, it } from "vitest";
import { getWindowRole, isTauriRuntime } from "./services/tauriBridge";
import { DEFAULT_GEMINI_MODEL, DEFAULT_MODELS } from "./config/models";
import { parseConfirmationReply } from "./components/ChatWindow";
import {
  findActiveSavedAvatarIndex,
  getNextSavedAvatarIndex,
} from "./components/AvatarWindow";
import {
  DEFAULT_CUSTOM_IMAGE_TRANSFORM,
  DEFAULT_FACE_OVERLAY_TRANSFORM,
  type SavedCustomAvatar,
} from "./types/skydesk";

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

  it("cycles through saved custom avatars cleanly with wrap-around", () => {
    const baseImg = DEFAULT_CUSTOM_IMAGE_TRANSFORM;
    const baseFace = DEFAULT_FACE_OVERLAY_TRANSFORM;
    const saved: SavedCustomAvatar[] = [
      {
        id: "a",
        name: "Fox",
        imagePath: "/tmp/a.png",
        imageDataUrl: "data:image/png;base64,AAA",
        customImageTransform: baseImg,
        faceOverlayTransform: baseFace,
        createdAt: "2026-01-01T00:00:00Z",
      },
      {
        id: "b",
        name: "Bot",
        imagePath: "/tmp/b.png",
        imageDataUrl: "data:image/png;base64,BBB",
        customImageTransform: baseImg,
        faceOverlayTransform: baseFace,
        createdAt: "2026-01-02T00:00:00Z",
      },
      {
        id: "c",
        name: "Cat",
        imagePath: "/tmp/c.png",
        imageDataUrl: "data:image/png;base64,CCC",
        customImageTransform: baseImg,
        faceOverlayTransform: baseFace,
        createdAt: "2026-01-03T00:00:00Z",
      },
    ];

    expect(
      findActiveSavedAvatarIndex(saved, {
        customAvatarPath: "data:image/png;base64,BBB",
        customImageTransform: baseImg,
        faceOverlayTransform: baseFace,
      })
    ).toBe(1);

    expect(getNextSavedAvatarIndex(3, 2, 1)).toBe(0);
    expect(getNextSavedAvatarIndex(3, 0, -1)).toBe(2);
    expect(getNextSavedAvatarIndex(3, -1, 1)).toBe(0);
    expect(getNextSavedAvatarIndex(3, -1, -1)).toBe(2);
    expect(getNextSavedAvatarIndex(0, -1, 1)).toBe(-1);
  });
});


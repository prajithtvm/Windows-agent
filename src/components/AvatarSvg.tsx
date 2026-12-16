import React, { useEffect, useRef, useState } from "react";
import {
  DEFAULT_CUSTOM_IMAGE_TRANSFORM,
  DEFAULT_FACE_OVERLAY_TRANSFORM,
  type AvatarExpression,
  type AvatarInteractionState,
  type CustomImageTransform,
  type FaceOverlayTransform,
} from "../types/skydesk";

interface AvatarSvgProps {
  preset: string;
  customImageUrl?: string | null;
  customImageTransform?: CustomImageTransform;
  faceOverlayTransform?: FaceOverlayTransform;
  state: AvatarInteractionState;
  expression?: AvatarExpression;
  gaze?: { x: number; y: number }; // normalized -1..1
  amplitude: number; // 0..1
  lipSpread?: number; // 0..1 vowel width
  size: number;
  idleAnimation: boolean;
  lightweightMode: boolean;
  animationSpeed: number;
}

const PRESET_PALETTES: Record<
  string,
  { body: string; rim: string; cheek: string; eye: string; accent: string }
> = {
  orbital: {
    body: "#0ea5e9",
    rim: "#e0f2fe",
    cheek: "#7dd3fc",
    eye: "#0f172a",
    accent: "#38bdf8",
  },
  skyfox: {
    body: "#f97316",
    rim: "#ffedd5",
    cheek: "#fdba74",
    eye: "#1e293b",
    accent: "#fb923c",
  },
  aura: {
    body: "#14b8a6",
    rim: "#ccfbf1",
    cheek: "#5eead4",
    eye: "#0f172a",
    accent: "#2dd4bf",
  },
  buddy: {
    body: "#6366f1",
    rim: "#e0e7ff",
    cheek: "#a5b4fc",
    eye: "#0f172a",
    accent: "#818cf8",
  },
};

interface AnimatedFaceFeaturesProps {
  eyeColor: string;
  cheekColor: string;
  showCheeks: boolean;
  cheekOpacity: number;
  effectiveExpr: AvatarExpression;
  state: AvatarInteractionState;
  blinking: boolean;
  gx: number;
  gy: number;
  clampedAmp: number;
  lipSpread: number;
  mouthOpen: number;
  drawEyeSockets?: boolean;
}

const AnimatedFaceFeatures: React.FC<AnimatedFaceFeaturesProps> = ({
  eyeColor,
  cheekColor,
  showCheeks,
  cheekOpacity,
  effectiveExpr,
  state,
  blinking,
  gx,
  gy,
  clampedAmp,
  lipSpread,
  mouthOpen,
  drawEyeSockets = true,
}) => (
  <>
    {showCheeks && (
      <>
        <circle cx="43" cy="78" r="5.5" fill={cheekColor} opacity={cheekOpacity} />
        <circle cx="97" cy="78" r="5.5" fill={cheekColor} opacity={cheekOpacity} />
      </>
    )}

    {/* Expressive Eyebrows (always visible, lifting subtly with voice amplitude) */}
    <g
      stroke={eyeColor}
      strokeWidth="2.3"
      strokeLinecap="round"
      opacity={effectiveExpr === "sleepy" ? 0.45 : 0.8}
      style={{
        transform: `translateY(${(
          blinking
            ? 1.5
            : state === "speaking"
              ? -(clampedAmp * 2.2)
              : 0
        ).toFixed(2)}px)`,
        transition: "transform 95ms ease-out",
      }}
    >
      {effectiveExpr === "curious" ? (
        <>
          <path d="M 45 55 Q 52 50 59 55" fill="none" />
          <path d="M 81 57 Q 88 55 95 57" fill="none" />
        </>
      ) : effectiveExpr === "focused" ? (
        <>
          <line x1="46" y1="54" x2="58" y2="57.5" />
          <line x1="94" y1="54" x2="82" y2="57.5" />
        </>
      ) : effectiveExpr === "concerned" || effectiveExpr === "sad" ? (
        <>
          <path d="M 45 57 Q 52 54 58 53" fill="none" />
          <path d="M 95 57 Q 88 54 82 53" fill="none" />
        </>
      ) : effectiveExpr === "surprised" || effectiveExpr === "excited" ? (
        <>
          <path d="M 45 52 Q 52 46.5 59 52" fill="none" />
          <path d="M 81 52 Q 88 46.5 95 52" fill="none" />
        </>
      ) : effectiveExpr === "happy" || effectiveExpr === "wink" ? (
        <>
          <path d="M 45 54 Q 52 49.5 59 54" fill="none" />
          <path d="M 81 54 Q 88 49.5 95 54" fill="none" />
        </>
      ) : (
        <>
          <path d="M 46 56 Q 52 53.5 58 56" fill="none" />
          <path d="M 82 56 Q 88 53.5 94 56" fill="none" />
        </>
      )}
    </g>

    {/* Eyes with cursor-tracking pupils, blinking & realistic expressions */}
    {effectiveExpr === "sleepy" ? (
      <g stroke={eyeColor} strokeWidth="3" strokeLinecap="round">
        <path d="M 46 67 Q 52 70 58 67" fill="none" />
        <path d="M 82 67 Q 88 70 94 67" fill="none" />
      </g>
    ) : blinking ? (
      <g stroke={eyeColor} strokeWidth="3" strokeLinecap="round">
        <line x1="46" y1="67" x2="58" y2="67" />
        <line x1="82" y1="67" x2="94" y2="67" />
      </g>
    ) : effectiveExpr === "wink" && state !== "speaking" ? (
      <g>
        <circle cx="52" cy="66" r="7.2" fill="#ffffff" opacity="0.82" />
        <circle cx="52" cy="66" r="5.2" fill={eyeColor} />
        <circle cx="53.8" cy="64" r="1.8" fill="#ffffff" />
        <path d="M 82 67 Q 88 61 94 67" fill="none" stroke={eyeColor} strokeWidth="3" strokeLinecap="round" />
      </g>
    ) : (effectiveExpr === "happy" || effectiveExpr === "excited") && state !== "speaking" ? (
      <g stroke={eyeColor} strokeWidth="3.2" strokeLinecap="round" fill="none">
        <path d="M 46 68 Q 52 60 58 68" />
        <path d="M 82 68 Q 88 60 94 68" />
      </g>
    ) : state === "error" ? (
      <g stroke="#dc2626" strokeWidth="3" strokeLinecap="round">
        <line x1="48" y1="62" x2="56" y2="70" />
        <line x1="56" y1="62" x2="48" y2="70" />
        <line x1="84" y1="62" x2="92" y2="70" />
        <line x1="92" y1="62" x2="84" y2="70" />
      </g>
    ) : (
      <g>
        {drawEyeSockets && (
          <>
            <circle
              cx="52"
              cy="66"
              r={effectiveExpr === "surprised" ? 8.2 : 7.2}
              fill="#ffffff"
              opacity="0.82"
            />
            <circle
              cx="88"
              cy="66"
              r={effectiveExpr === "surprised" ? 8.2 : 7.2}
              fill="#ffffff"
              opacity="0.82"
            />
          </>
        )}
        <g
          style={{
            transform: `translate(${gx.toFixed(2)}px, ${gy.toFixed(2)}px)`,
            transition: "transform 85ms ease-out",
          }}
        >
          <circle
            cx="52"
            cy="66"
            r={effectiveExpr === "surprised" ? 4.4 : 5.2}
            fill={eyeColor}
          />
          <circle
            cx="88"
            cy="66"
            r={effectiveExpr === "surprised" ? 4.4 : 5.2}
            fill={eyeColor}
          />
          <circle cx="53.8" cy="64" r="1.8" fill="#ffffff" />
          <circle cx="89.8" cy="64" r="1.8" fill="#ffffff" />
        </g>
      </g>
    )}

    {/* Mouth / Lips: syllable & formant articulated when speaking, expressive shapes otherwise */}
    {state === "speaking" || (state === "listening" && clampedAmp > 0.04) ? (
      clampedAmp < 0.08 ? (
        <path
          d="M 62 82.5 Q 70 83.2 78 82.5"
          fill="none"
          stroke={eyeColor}
          strokeWidth="2.6"
          strokeLinecap="round"
        />
      ) : (
        <g>
          <ellipse
            cx="70"
            cy={81.5 + clampedAmp * 1.4}
            rx={5.2 + lipSpread * 4.8}
            ry={Math.max(1.5, mouthOpen * 0.48)}
            fill={eyeColor}
          />
          {clampedAmp > 0.44 && lipSpread > 0.42 && (
            <ellipse
              cx="70"
              cy={81.5 + clampedAmp * 1.4 - mouthOpen * 0.25}
              rx={3.4 + lipSpread * 2.2}
              ry={Math.max(0.8, mouthOpen * 0.12)}
              fill="#ffffff"
              opacity="0.88"
            />
          )}
          {mouthOpen > 5.5 && (
            <ellipse
              cx="70"
              cy={81.5 + clampedAmp * 1.4 + mouthOpen * 0.22}
              rx={3.4 + lipSpread * 1.4}
              ry={mouthOpen * 0.16}
              fill="#fb7185"
              opacity="0.9"
            />
          )}
        </g>
      )
    ) : state === "thinking" ? (
      <g fill={eyeColor}>
        <circle cx="62" cy="82" r="2.2" />
        <circle cx="70" cy="82" r="2.2" />
        <circle cx="78" cy="82" r="2.2" />
      </g>
    ) : effectiveExpr === "surprised" ? (
      <ellipse cx="70" cy="83" rx="4.5" ry="5.5" fill={eyeColor} />
    ) : effectiveExpr === "concerned" || effectiveExpr === "sad" ? (
      <path
        d="M 61 86 Q 70 79 79 86"
        fill="none"
        stroke={effectiveExpr === "concerned" ? "#dc2626" : eyeColor}
        strokeWidth="2.8"
        strokeLinecap="round"
      />
    ) : effectiveExpr === "happy" || effectiveExpr === "excited" || effectiveExpr === "wink" ? (
      <path
        d="M 59 79 Q 70 90 81 79"
        fill="none"
        stroke={eyeColor}
        strokeWidth="3"
        strokeLinecap="round"
      />
    ) : (
      <path
        d="M 60 80 Q 70 87 80 80"
        fill="none"
        stroke={eyeColor}
        strokeWidth="2.8"
        strokeLinecap="round"
      />
    )}
  </>
);

export const AvatarSvg: React.FC<AvatarSvgProps> = ({
  preset,
  customImageUrl,
  customImageTransform,
  faceOverlayTransform,
  state,
  expression = "neutral",
  gaze = { x: 0, y: 0 },
  amplitude,
  lipSpread = 0.5,
  size,
  idleAnimation,
  lightweightMode,
  animationSpeed,
}) => {
  const [blinking, setBlinking] = useState(false);
  const blinkTimerRef = useRef<number | null>(null);

  useEffect(() => {
    if (lightweightMode || !idleAnimation || state === "paused") {
      setBlinking(false);
      return;
    }

    let cancelled = false;
    const scheduleBlink = () => {
      const delay = 2400 + Math.random() * 3400;
      blinkTimerRef.current = window.setTimeout(() => {
        if (cancelled) return;
        setBlinking(true);
        window.setTimeout(() => {
          if (cancelled) return;
          setBlinking(false);
          if (Math.random() < 0.22) {
            window.setTimeout(() => {
              if (cancelled) return;
              setBlinking(true);
              window.setTimeout(() => {
                if (!cancelled) {
                  setBlinking(false);
                  scheduleBlink();
                }
              }, 115);
            }, 130);
          } else {
            scheduleBlink();
          }
        }, 135);
      }, delay);
    };

    scheduleBlink();
    return () => {
      cancelled = true;
      if (blinkTimerRef.current !== null) {
        clearTimeout(blinkTimerRef.current);
      }
    };
  }, [lightweightMode, idleAnimation, state]);

  const palette = PRESET_PALETTES[preset] ?? PRESET_PALETTES.orbital;
  const clampedAmp = Math.max(0, Math.min(1, amplitude));
  const clampedSpread = Math.max(0, Math.min(1, lipSpread));
  const mouthOpen =
    state === "speaking" || (state === "listening" && clampedAmp > 0.04)
      ? Math.max(1.8, Math.min(14.5, 1.4 + clampedAmp * 13.1))
      : 2;

  const shouldFloat = idleAnimation && !lightweightMode && state !== "paused";
  const duration = `${(3.6 / Math.max(0.4, animationSpeed || 1)).toFixed(2)}s`;

  const gx =
    state === "thinking"
      ? 2.2
      : state === "idle" || state === "speaking" || state === "listening"
        ? Math.max(-1, Math.min(1, gaze.x)) * 3.2
        : 0;
  const gy =
    state === "thinking"
      ? -1.6
      : state === "idle" || state === "speaking" || state === "listening"
        ? Math.max(-1, Math.min(1, gaze.y)) * 2.4
        : 0;

  const headTiltDeg =
    expression === "curious"
      ? -4.5
      : state === "listening"
        ? 3.0
        : state === "idle" && !lightweightMode
          ? Math.max(-3.5, Math.min(3.5, gaze.x * 3.5))
          : 0;

  const effectiveExpr: AvatarExpression =
    state === "error"
      ? "concerned"
      : state === "paused"
        ? "sleepy"
        : expression;

  const cheekOpacity =
    effectiveExpr === "happy" || state === "speaking" ? 0.8 : 0.48;

  if (customImageUrl) {
    const imgT: CustomImageTransform = {
      ...DEFAULT_CUSTOM_IMAGE_TRANSFORM,
      ...customImageTransform,
    };
    const faceT: FaceOverlayTransform = {
      ...DEFAULT_FACE_OVERLAY_TRANSFORM,
      ...faceOverlayTransform,
    };
    const speakScale = state === "speaking" ? 1 + clampedAmp * 0.035 : 1;
    const totalScaleX = faceT.scale * faceT.scaleX;
    const totalScaleY = faceT.scale * faceT.scaleY;
    const faceGroupTransform = `translate(${70 + faceT.offsetX} ${
      74 + faceT.offsetY
    }) rotate(${faceT.rotate}) scale(${totalScaleX} ${totalScaleY}) translate(-70 -74)`;

    return (
      <div
        className={`relative flex items-center justify-center ${
          imgT.frameMode === "circle" ? "overflow-hidden rounded-full" : "overflow-visible"
        } ${shouldFloat ? "avatar-float" : ""}`}
        style={
          {
            width: size,
            height: size,
            "--anim-duration": duration,
            opacity: state === "paused" ? 0.58 : 1,
            background: "transparent",
          } as React.CSSProperties
        }
      >
        <img
          src={customImageUrl}
          alt="SKYDESK companion avatar"
          draggable={false}
          className={`h-full w-full select-none ${
            imgT.fitMode === "cover" ? "object-cover" : "object-contain"
          }`}
          style={{
            transform: `translate(${imgT.offsetX}%, ${imgT.offsetY}%) scale(${(
              imgT.scale * speakScale
            ).toFixed(3)}) rotate(${(imgT.rotate + headTiltDeg).toFixed(2)}deg)`,
            transition: "transform 90ms ease-out",
          }}
        />

        {faceT.visible && (
          <svg
            role="img"
            aria-label={`SKYDESK animated face (${state}, ${effectiveExpr})`}
            viewBox="0 0 140 140"
            className="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
          >
            <g transform={faceGroupTransform}>
              <AnimatedFaceFeatures
                eyeColor={faceT.featureColor || "#0f172a"}
                cheekColor="#fda4af"
                showCheeks={faceT.showCheeks}
                cheekOpacity={cheekOpacity}
                effectiveExpr={effectiveExpr}
                state={state}
                blinking={blinking}
                gx={gx}
                gy={gy}
                clampedAmp={clampedAmp}
                lipSpread={clampedSpread}
                mouthOpen={mouthOpen}
                drawEyeSockets={true}
              />
            </g>
          </svg>
        )}
      </div>
    );
  }

  return (
    <div
      className={`relative flex items-center justify-center ${shouldFloat ? "avatar-float" : ""}`}
      style={
        {
          width: size,
          height: size,
          "--anim-duration": duration,
          opacity: state === "paused" ? 0.58 : 1,
        } as React.CSSProperties
      }
    >
      <svg
        role="img"
        aria-label={`SKYDESK avatar (${state}, ${effectiveExpr})`}
        viewBox="0 0 140 140"
        className="h-full w-full"
        style={{
          transform: `rotate(${headTiltDeg}deg) scaleY(${
            state === "speaking" ? 1 + clampedAmp * 0.025 : 1
          })`,
          transition: "transform 130ms ease-out",
        }}
      >
        {/* Fox ears if skyfox preset */}
        {preset === "skyfox" && (
          <g
            style={{
              transformOrigin: "70px 44px",
              transform:
                effectiveExpr === "curious" || state === "listening"
                  ? "rotate(-3deg)"
                  : undefined,
              transition: "transform 180ms ease-out",
            }}
          >
            <polygon points="28,44 38,14 58,34" fill={palette.body} />
            <polygon points="112,44 102,14 82,34" fill={palette.body} />
            <polygon points="34,39 40,21 53,33" fill={palette.rim} />
            <polygon points="106,39 100,21 87,33" fill={palette.rim} />
          </g>
        )}

        {/* Antenna for orbital */}
        {preset === "orbital" && (
          <g>
            <line
              x1="70"
              y1="20"
              x2={70 + gx * 0.8}
              y2="10"
              stroke={palette.rim}
              strokeWidth="3.5"
              strokeLinecap="round"
            />
            <circle
              cx={70 + gx * 0.8}
              cy="9"
              r={state === "speaking" ? 5 + clampedAmp * 1.4 : 5}
              fill={
                state === "listening"
                  ? "#22c55e"
                  : state === "error"
                    ? "#ef4444"
                    : effectiveExpr === "happy"
                      ? "#34d399"
                      : palette.accent
              }
            />
          </g>
        )}

        {/* Main friendly circular head (borderless) */}
        <circle cx="70" cy="72" r="50" fill={palette.body} />

        {/* Soft face visor */}
        <rect x="33" y="46" width="74" height="50" rx="24" fill={palette.rim} />

        <AnimatedFaceFeatures
          eyeColor={palette.eye}
          cheekColor={palette.cheek}
          showCheeks={true}
          cheekOpacity={cheekOpacity}
          effectiveExpr={effectiveExpr}
          state={state}
          blinking={blinking}
          gx={gx}
          gy={gy}
          clampedAmp={clampedAmp}
          lipSpread={clampedSpread}
          mouthOpen={mouthOpen}
          drawEyeSockets={true}
        />
      </svg>
    </div>
  );
};

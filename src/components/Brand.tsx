import { useId } from "react";

/**
 * Flux Code brand mark. This mirrors the approved flux-code-logo.svg asset
 * (dark rounded square, blue-gradient F) so the UI, window icon and installer
 * artwork all share the same shape and colors.
 */
export function BrandMark({
  size = 22,
  className,
}: {
  size?: number;
  className?: string;
}) {
  const uid = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const blue = `flux-blue-${uid}`;
  const panel = `flux-panel-${uid}`;
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 512 512"
      fill="none"
      className={className}
      aria-hidden
    >
      <defs>
        <linearGradient
          id={blue}
          x1="104"
          y1="118"
          x2="405"
          y2="398"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0" stopColor="#82d5ff" />
          <stop offset="0.48" stopColor="#3899ff" />
          <stop offset="1" stopColor="#526bff" />
        </linearGradient>
        <linearGradient
          id={panel}
          x1="50"
          y1="38"
          x2="462"
          y2="478"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0" stopColor="#171d28" />
          <stop offset="1" stopColor="#0b0e14" />
        </linearGradient>
      </defs>
      <rect x="24" y="24" width="464" height="464" rx="118" fill={`url(#${panel})`} />
      <rect
        x="25.5"
        y="25.5"
        width="461"
        height="461"
        rx="116.5"
        fill="none"
        stroke="#303b4a"
        strokeWidth="3"
      />
      <path
        d="M144 132h207c31 0 49 18 49 49v13H214v57h144v47H214v82h-70V132Z"
        fill={`url(#${blue})`}
      />
      <path
        d="M163 151v207"
        fill="none"
        stroke="#cceeff"
        strokeLinecap="round"
        strokeOpacity=".42"
        strokeWidth="5"
      />
      <circle cx="372" cy="157" r="8" fill="#e7f6ff" />
    </svg>
  );
}

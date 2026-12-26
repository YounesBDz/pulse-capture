interface LogoProps {
  size?: number;
  showWordmark?: boolean;
}

export function PulseLogo({ size = 34, showWordmark = false }: LogoProps) {
  return (
    <div className="inline-flex items-center gap-3 select-none">
      <svg
        width={size}
        height={size}
        viewBox="0 0 512 512"
        fill="none"
        aria-hidden="true"
      >
        <defs>
          <linearGradient
            id="pulseRecGrad"
            x1="48"
            y1="48"
            x2="464"
            y2="464"
            gradientUnits="userSpaceOnUse"
          >
            <stop offset="0%" stopColor="#7C5CFF" />
            <stop offset="100%" stopColor="#22D3EE" />
          </linearGradient>
          <radialGradient id="pulseRecDot" cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor="#FF6B85" />
            <stop offset="65%" stopColor="#FF4D6A" />
            <stop offset="100%" stopColor="#E11D48" />
          </radialGradient>
        </defs>
        <rect
          x="28"
          y="28"
          width="456"
          height="456"
          rx="112"
          fill="#141826"
          stroke="#2A3148"
          strokeWidth="18"
        />
        <path
          d="M112 178V132C112 121 121 112 132 112H178"
          stroke="url(#pulseRecGrad)"
          strokeWidth="32"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
        <path
          d="M334 112H380C391 112 400 121 400 132V178"
          stroke="url(#pulseRecGrad)"
          strokeWidth="32"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
        <path
          d="M400 334V380C400 391 391 400 380 400H334"
          stroke="url(#pulseRecGrad)"
          strokeWidth="32"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
        <path
          d="M178 400H132C121 400 112 391 112 380V334"
          stroke="url(#pulseRecGrad)"
          strokeWidth="32"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
        <circle
          cx="256"
          cy="256"
          r="108"
          stroke="url(#pulseRecGrad)"
          strokeWidth="28"
        />
        <circle cx="256" cy="256" r="62" fill="url(#pulseRecDot)" />
      </svg>
      {showWordmark && (
        <div className="flex flex-col leading-tight">
          <span className="font-display text-base font-bold tracking-tight">
            Pulse{" "}
            <span className="bg-gradient-to-r from-[#7C5CFF] to-[#22D3EE] bg-clip-text text-transparent">
              Capture
            </span>
          </span>
          <span className="text-[10px] font-medium tracking-[0.16em] uppercase text-[var(--muted)]">
            NVENC Zero-Copy
          </span>
        </div>
      )}
    </div>
  );
}

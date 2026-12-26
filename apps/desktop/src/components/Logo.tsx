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
            id="pulseLogoGrad"
            x1="64"
            y1="64"
            x2="448"
            y2="448"
            gradientUnits="userSpaceOnUse"
          >
            <stop offset="0%" stopColor="#7C5CFF" />
            <stop offset="100%" stopColor="#22D3EE" />
          </linearGradient>
        </defs>
        <path
          d="M224 44.5C243.8 33.1 268.2 33.1 288 44.5L430.5 126.8C450.3 138.2 462.5 159.3 462.5 182.2V346.8C462.5 369.7 450.3 390.8 430.5 402.2L288 484.5C268.2 495.9 243.8 495.9 224 484.5L81.5 402.2C61.7 390.8 49.5 369.7 49.5 346.8V182.2C49.5 159.3 61.7 138.2 81.5 126.8L224 44.5Z"
          fill="#141826"
          stroke="url(#pulseLogoGrad)"
          strokeWidth="32"
          strokeLinejoin="round"
        />
        <path
          d="M118 266H172L208 168L258 352L296 244L324 266H348"
          stroke="url(#pulseLogoGrad)"
          strokeWidth="36"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
        <circle cx="384" cy="266" r="32" fill="url(#pulseLogoGrad)" />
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

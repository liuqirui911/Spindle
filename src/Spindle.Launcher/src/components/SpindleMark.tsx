interface SpindleMarkProps {
  size?: number;
}

export function SpindleMark({ size = 18 }: SpindleMarkProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 128 128"
      fill="none"
      aria-hidden="true"
    >
      <path d="M44 28H78L67 39H46V58H52L41 69L35 63V37L44 28Z" fill="#006466" />
      <path d="M87 59L93 65V91L84 100H50L61 89H82V70H76L87 59Z" fill="#006466" />
      <g transform="translate(64 64) rotate(-45)">
        <path
          fillRule="evenodd"
          clipRule="evenodd"
          d="M-24 0L-10 -9L14 -9L50 0L14 9L-10 9L-24 0ZM-5 0L4 -2.6L15 -2.6L23 0L15 2.6L4 2.6L-5 0Z"
          fill="#17a8aa"
        />
        <path d="M-47 -5L-35 -9L-28 0L-35 9L-47 5L-40 0L-47 -5Z" fill="#17a8aa" />
      </g>
    </svg>
  );
}

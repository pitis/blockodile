/** Blockodile's crocodile, as the app icon draws it; `angry` is the one that blocks. */
export function BlockodileLogo({
  size = 28,
  angry = false,
  className,
}: {
  size?: number;
  angry?: boolean;
  className?: string;
}) {
  return (
    <img
      src={angry ? '/brand/blockodile-angry.svg' : '/brand/blockodile.svg'}
      alt=""
      width={size}
      height={size}
      className={className}
      style={{ width: size, height: size }}
      decoding="async"
    />
  );
}

/** The icon beside the name, as the site's home link reads it. */
export function BlockodileLockup({ className = '' }: { className?: string }) {
  return (
    <span className={`inline-flex items-center gap-2.5 ${className}`}>
      <BlockodileLogo size={28} />
      <span className="text-[17px] font-semibold tracking-[-0.02em]">Blockodile</span>
    </span>
  );
}

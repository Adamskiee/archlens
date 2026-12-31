import type { SVGProps } from 'react';

export interface IconProps extends Omit<SVGProps<SVGSVGElement>, 'viewBox' | 'fill'> {
  size?: number;
}

function SvgIcon({ size = 16, className, children, ...props }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.4}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      className={className}
      {...props}
    >
      {children}
    </svg>
  );
}

export function IconSearch(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <circle cx="7" cy="7" r="4.5" />
      <path d="M10.5 10.5 14 14" />
    </SvgIcon>
  );
}

export function IconFolderOpen(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h3l1.3 1.5h4.7A1.5 1.5 0 0 1 14 6v1H2V4.5Z" />
      <path d="M2 7h12l-1.1 5a1.5 1.5 0 0 1-1.5 1.2H4.6A1.5 1.5 0 0 1 3.1 12L2 7Z" />
    </SvgIcon>
  );
}

export function IconRefresh(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M13 8a5 5 0 1 1-1.46-3.54L13 6" />
      <path d="M13 2.5V6h-3.5" />
    </SvgIcon>
  );
}

export function IconFitView(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M2.5 5.5v-2a1 1 0 0 1 1-1h2" />
      <path d="M10.5 2.5h2a1 1 0 0 1 1 1v2" />
      <path d="M13.5 10.5v2a1 1 0 0 1-1 1h-2" />
      <path d="M5.5 13.5h-2a1 1 0 0 1-1-1v-2" />
      <rect x="5.5" y="5.5" width="5" height="5" rx="0.8" />
    </SvgIcon>
  );
}

export function IconGitDiff(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <circle cx="4.5" cy="4" r="1.5" />
      <circle cx="11.5" cy="12" r="1.5" />
      <circle cx="4.5" cy="12" r="1.5" />
      <path d="M4.5 5.5v5" />
      <path d="M6 4h3a2.5 2.5 0 0 1 2.5 2.5v4" />
    </SvgIcon>
  );
}

export function IconPath(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <circle cx="3.5" cy="12" r="1.5" />
      <circle cx="12.5" cy="4" r="1.5" />
      <path d="M5 12h3.5a2 2 0 0 0 2-2V6a2 2 0 0 1 0.5-1.3" />
      <path d="m10 4 1 0" />
    </SvgIcon>
  );
}

export function IconExpandAll(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <rect x="2.5" y="2.5" width="11" height="11" rx="1.5" />
      <path d="M8 5.2v5.6" />
      <path d="M5.2 8h5.6" />
    </SvgIcon>
  );
}

export function IconCollapseAll(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <rect x="2.5" y="2.5" width="11" height="11" rx="1.5" />
      <path d="M5.2 8h5.6" />
    </SvgIcon>
  );
}

export function IconSidebar(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
      <path d="M6 2.5v11" />
    </SvgIcon>
  );
}

export function IconPanel(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
      <path d="M2 9.5h12" />
    </SvgIcon>
  );
}

export function IconDiagnostics(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <circle cx="8" cy="8" r="5.5" />
      <path d="M8 5v3.5" />
      <path d="M8 11h.01" />
    </SvgIcon>
  );
}

export function IconActivity(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M2 8.5h2.5l1.8-4 2.8 7 1.8-3H14" />
    </SvgIcon>
  );
}

export function IconSettings(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <circle cx="8" cy="8" r="2.2" />
      <path d="M8 2v1.6M8 12.4V14M2 8h1.6M12.4 8H14M3.8 3.8l1.1 1.1M11.1 11.1l1.1 1.1M12.2 3.8l-1.1 1.1M4.9 11.1l-1.1 1.1" />
    </SvgIcon>
  );
}

export function IconCommand(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M5.5 5.5A1.75 1.75 0 1 1 7.25 3.75v8.5A1.75 1.75 0 1 1 5.5 10.5h5A1.75 1.75 0 1 1 8.75 12.25v-8.5A1.75 1.75 0 1 1 10.5 5.5h-5Z" />
    </SvgIcon>
  );
}

export function IconLayers(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M8 2.5 13.5 5.5 8 8.5 2.5 5.5 8 2.5Z" />
      <path d="M2.5 8.5 8 11.5l5.5-3" />
      <path d="M2.5 11.5 8 14l5.5-2.5" />
    </SvgIcon>
  );
}

export function IconBookmark(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M4 2.5h8a1 1 0 0 1 1 1v10l-5-3-5 3v-10a1 1 0 0 1 1-1Z" />
    </SvgIcon>
  );
}

export function IconClose(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M4 4l8 8" />
      <path d="M12 4l-8 8" />
    </SvgIcon>
  );
}

export function IconCopy(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <rect x="5.5" y="5.5" width="7.5" height="8" rx="1.2" />
      <path d="M3 10.5V3.7A1.2 1.2 0 0 1 4.2 2.5h5.8" />
    </SvgIcon>
  );
}

export function IconArrowLeft(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M12.5 8h-9" />
      <path d="M7 4.5 3.5 8 7 11.5" />
    </SvgIcon>
  );
}

export function IconArrowRight(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M3.5 8h9" />
      <path d="M9 4.5 12.5 8 9 11.5" />
    </SvgIcon>
  );
}

export function IconPin(props: IconProps) {
  return (
    <SvgIcon {...props}>
      <path d="M6 2.5h4l-.6 4 2.1 2v1H4.5v-1l2.1-2L6 2.5Z" />
      <path d="M8 9.5v4" />
    </SvgIcon>
  );
}

export type ProviderId = "commandCode" | "grok" | "openCode" | "codex" | "muse" | "gemini";

export type PanelTab = "overview" | ProviderId;

export type Appearance = "dark" | "light" | "translucent";

export interface TokenTotals {
  input: number;
  output: number;
  cacheRead: number;
  cacheWrite: number;
  reasoning: number;
}

export interface UsageWindow {
  costUsd: number;
  tokens: TokenTotals;
  records: number;
}

export type ProviderStatus =
  { state: "ok" } | { state: "notFound"; path: string } | { state: "error"; message: string };

export interface GrokLimits {
  creditUsagePercent: number | null;
  periodStart: string;
  periodEnd: string;
  tier?: string | null;
  fetchedAt: string;
}

export interface WindowLimit {
  percentUsed: number;
  used: number;
  cap: number;
  resetAt: string;
}

export interface CommandCodeLimits {
  plan?: string | null;
  planId?: string | null;
  status?: string | null;
  usagePercent: number;
  creditsTotal: number;
  creditsRemaining: number;
  requestsThisPeriod: number;
  periodBasis?: string | null;
  renewsAt?: string | null;
  daysToRenew?: number | null;
  fiveHour?: WindowLimit | null;
  weekly?: WindowLimit | null;
  fetchedAt: string;
}

export interface OpenCodeGoWindow {
  percent: number;
  status?: string | null;
  resetsAt: string;
}

export interface OpenCodeGoLimits {
  rolling?: OpenCodeGoWindow | null;
  weekly?: OpenCodeGoWindow | null;
  monthly?: OpenCodeGoWindow | null;
  fetchedAt: string;
}

export interface CodexWindow {
  percentUsed: number;
  windowMinutes?: number | null;
  resetsAt?: string | null;
}

export interface CodexLimits {
  primary?: CodexWindow | null;
  secondary?: CodexWindow | null;
  monthly?: CodexWindow | null;
  plan?: string | null;
  fetchedAt: string;
}

export interface MuseLimits {
  plan?: string | null;
  percentUsed?: number | null;
  resetsAt?: string | null;
  statusSubtitle?: string | null;
  state?: string | null;
  quotaStatus?: string | null;
  topupBalance?: number | null;
  topupTotal?: number | null;
  topupRowLabel?: string | null;
  fetchedAt: string;
}

export interface GeminiWindow {
  percentUsed?: number | null;
  used?: number | null;
  remaining?: number | null;
  limit?: number | null;
  resetsAt?: string | null;
  window?: string | null;
}

export interface GeminiLimits {
  plan?: string | null;
  percentUsed?: number | null;
  used?: number | null;
  remaining?: number | null;
  limit?: number | null;
  resetsAt?: string | null;
  window?: string | null;
  weekly?: GeminiWindow | null;
  fetchedAt: string;
}

export type FavoriteId = "grok" | "commandCode" | "openCode" | "codex" | "muse" | "gemini";

export interface AccountEntry {
  name: string;
  active: boolean;
}

export interface AccountMenuState {
  provider: ProviderId;
  accounts?: AccountEntry[];
  switching?: boolean;
  error?: string;
}

export interface ProviderUsage {
  provider: ProviderId;
  status: ProviderStatus;
  account?: string | null;
  today: UsageWindow;
  last7d: UsageWindow;
  last30d: UsageWindow;
  lastRecordAt?: string | null;
  grok?: GrokLimits | null;
  commandCode?: CommandCodeLimits | null;
  openCodeGo?: OpenCodeGoLimits | null;
  codex?: CodexLimits | null;
  muse?: MuseLimits | null;
  gemini?: GeminiLimits | null;
}

export interface UsageSnapshot {
  generatedAt: string;
  providers: ProviderUsage[];
}

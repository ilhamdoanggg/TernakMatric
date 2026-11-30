import type { SpeciesCategory } from "@ternakmatric/api-contracts";

const ID_LOCALE = "id-ID";

const integerFormatter = new Intl.NumberFormat(ID_LOCALE, {
  maximumFractionDigits: 0,
});

function decimalSeparator(): string {
  return (
    new Intl.NumberFormat(ID_LOCALE)
      .formatToParts(1.1)
      .find((part) => part.type === "decimal")?.value ?? ","
  );
}

function splitDecimalString(raw: string): {
  negative: boolean;
  integerPart: string;
  fractionPart: string;
} | null {
  const trimmed = raw.trim();
  const match = /^(-?)(\d+)(?:\.(\d+))?$/.exec(trimmed);
  if (!match) {
    return null;
  }
  return {
    negative: match[1] === "-",
    integerPart: match[2] ?? "0",
    fractionPart: match[3] ?? "",
  };
}

export function formatInteger(value: number | null | undefined): string {
  if (value === null || value === undefined || Number.isNaN(value)) {
    return "—";
  }
  return integerFormatter.format(value);
}

export function formatDecimal(
  raw: string | number | null | undefined,
  maxFractionDigits = 2,
): string {
  if (raw === null || raw === undefined || raw === "") {
    return "—";
  }
  const asString = typeof raw === "number" ? String(raw) : raw;
  const parsed = splitDecimalString(asString);
  if (!parsed) {
    return asString;
  }

  const formattedInt = integerFormatter.format(BigInt(parsed.integerPart));
  const trimmedFraction = parsed.fractionPart
    .slice(0, maxFractionDigits)
    .replace(/0+$/, "");
  const sign = parsed.negative && (formattedInt !== "0" || trimmedFraction !== "") ? "-" : "";

  if (!trimmedFraction) {
    return `${sign}${formattedInt}`;
  }
  return `${sign}${formattedInt}${decimalSeparator()}${trimmedFraction}`;
}

export function formatCurrency(
  raw: string | number | null | undefined,
  currency = "IDR",
): string {
  if (raw === null || raw === undefined || raw === "") {
    return "—";
  }
  const normalizedCurrency = currency.trim().toUpperCase() || "IDR";
  const parts = new Intl.NumberFormat(ID_LOCALE, {
    style: "currency",
    currency: normalizedCurrency,
    minimumFractionDigits: 0,
    maximumFractionDigits: 0,
  }).formatToParts(0);
  const symbol =
    parts.find((p) => p.type === "currency")?.value ?? normalizedCurrency;
  const formattedNumber = formatDecimal(raw, 2);
  if (formattedNumber === "—") {
    return "—";
  }
  if (formattedNumber.startsWith("-")) {
    return `-${symbol} ${formattedNumber.slice(1)}`;
  }
  return `${symbol} ${formattedNumber}`;
}

export function sumDecimalStrings(
  values: ReadonlyArray<string | null | undefined>,
  scale = 3,
): string | null {
  let hasAny = false;
  let totalScaled = 0n;
  const factor = 10n ** BigInt(scale);

  for (const item of values) {
    if (!item) continue;
    const parsed = splitDecimalString(item);
    if (!parsed) continue;
    hasAny = true;

    const paddedFrac = parsed.fractionPart
      .padEnd(scale, "0")
      .slice(0, scale);
    let scaled = BigInt(parsed.integerPart) * factor + BigInt(paddedFrac || "0");
    if (parsed.negative) {
      scaled = -scaled;
    }
    totalScaled += scaled;
  }

  if (!hasAny) {
    return null;
  }

  const negative = totalScaled < 0n;
  const absScaled = negative ? -totalScaled : totalScaled;
  const whole = absScaled / factor;
  const frac = absScaled % factor;
  const prefix = negative ? "-" : "";
  if (scale === 0 || frac === 0n) {
    return `${prefix}${whole.toString()}`;
  }
  const fracStr = frac.toString().padStart(scale, "0").replace(/0+$/, "");
  return `${prefix}${whole.toString()}.${fracStr}`;
}

export function formatDate(isoOrDate: string | null | undefined): string {
  if (!isoOrDate) return "—";
  const date = new Date(isoOrDate);
  if (Number.isNaN(date.getTime())) {
    return isoOrDate;
  }
  return new Intl.DateTimeFormat(ID_LOCALE, {
    dateStyle: "medium",
    timeZone: "UTC",
  }).format(date);
}

export function formatDateTime(isoStr: string | null | undefined): string {
  if (!isoStr) return "—";
  const date = new Date(isoStr);
  if (Number.isNaN(date.getTime())) {
    return isoStr;
  }
  return new Intl.DateTimeFormat(ID_LOCALE, {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone: "Asia/Jakarta",
  }).format(date);
}

export function generateUuid(): string {
  if (typeof globalThis.crypto !== "undefined" && typeof globalThis.crypto.randomUUID === "function") {
    return globalThis.crypto.randomUUID();
  }
  const hex = (len: number) =>
    Array.from({ length: len }, () =>
      Math.floor(Math.random() * 16).toString(16),
    ).join("");
  return `${hex(8)}-${hex(4)}-4${hex(3)}-a${hex(3)}-${hex(12)}`;
}

export function toIsoUtcOrNow(localDateTimeInput?: string): string {
  if (!localDateTimeInput?.trim()) {
    return new Date().toISOString();
  }
  const parsed = new Date(localDateTimeInput);
  return Number.isNaN(parsed.getTime())
    ? new Date().toISOString()
    : parsed.toISOString();
}

export function todayDateInput(): string {
  return new Date().toISOString().slice(0, 10);
}

export function speciesCategoryLabel(category: SpeciesCategory | string): string {
  const labels: Record<string, string> = {
    fish: "Ikan (Fish)",
    crustacean: "Krustasea (Crustacean)",
    mollusk: "Moluska (Mollusk)",
    poultry: "Unggas (Poultry)",
    mammal: "Mamalia (Mammal)",
    reptile: "Reptil (Reptile)",
    insect: "Serangga (Insect)",
    other: "Lainnya",
  };
  return labels[category] ?? category;
}

export class QueryError extends Error {}
export const MAX_QUERY_LENGTH = 1024;

/** The editor stores only the suffix; accept a full expression pasted from elsewhere. */
export function stripRoot(value) {
  return value.replace(/^\s*(?:this|\$)(?=$|[^\w$])/, '');
}

export function formula(value, mode = 'jsonpath') {
  let suffix = stripRoot(value).trim();
  if (suffix.length > MAX_QUERY_LENGTH)
    throw new QueryError('Formula exceeds 1,024 characters');
  if (/^[\p{L}_$]/u.test(suffix)) suffix = '.' + suffix;
  return (mode === 'javascript' ? 'this' : '$') + suffix;
}

// Detect decimal spellings that would change when converted to a JS number.
function decimalKey(text) {
  const [, sign, integer, fraction = '', exponent = '0'] = text.match(
    /^(-?)(\d+)(?:\.(\d+))?(?:[eE]([+-]?\d+))?$/,
  );
  let digits = (integer + fraction).replace(/^0+/, '');
  if (!digits) return '0';
  let power = Number(exponent) - fraction.length;
  const zeros = digits.match(/0+$/)?.[0].length ?? 0;
  digits = digits.slice(0, digits.length - zeros);
  power += zeros;
  return `${sign}${digits}e${power}`;
}
export function exactNumber(raw) {
  const number = Number(raw);
  if (raw.length === 1) {
    const code = raw.charCodeAt(0);
    if (code >= 48 && code <= 57) return true;
  }
  if (
    raw.length <= 15 &&
    !raw.includes('.') &&
    !raw.includes('e') &&
    !raw.includes('E')
  )
    return Number.isFinite(number);
  return (
    Number.isFinite(number) && decimalKey(raw) === decimalKey(String(number))
  );
}

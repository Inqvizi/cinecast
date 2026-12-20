import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const localesDir = path.resolve(__dirname, '../src/i18n/locales');
const enPath = path.join(localesDir, 'en.json');
const ukPath = path.join(localesDir, 'uk.json');

function flatten(obj, prefix = '', out = {}) {
  for (const [key, value] of Object.entries(obj)) {
    const fullKey = prefix ? `${prefix}.${key}` : key;
    if (value !== null && typeof value === 'object' && !Array.isArray(value)) {
      flatten(value, fullKey, out);
    } else {
      out[fullKey] = value;
    }
  }
  return out;
}

const en = flatten(JSON.parse(fs.readFileSync(enPath, 'utf8')));
const uk = flatten(JSON.parse(fs.readFileSync(ukPath, 'utf8')));

const enKeys = new Set(Object.keys(en));
const ukKeys = new Set(Object.keys(uk));

const errors = [];

for (const key of enKeys) {
  if (!ukKeys.has(key)) {
    errors.push(`Missing in uk.json: ${key}`);
  }
  if (typeof en[key] !== 'string' || en[key].trim() === '') {
    errors.push(`Empty or non-string value in en.json: ${key}`);
  }
}

for (const key of ukKeys) {
  if (!enKeys.has(key)) {
    errors.push(`Extra key in uk.json (missing in en.json): ${key}`);
  }
  if (typeof uk[key] !== 'string' || uk[key].trim() === '') {
    errors.push(`Empty or non-string value in uk.json: ${key}`);
  }
}

if (errors.length > 0) {
  console.error('i18n parity check failed:');
  for (const err of errors) {
    console.error(`  - ${err}`);
  }
  process.exit(1);
}

console.log(`i18n parity OK (${enKeys.size} keys verified across en.json and uk.json)`);

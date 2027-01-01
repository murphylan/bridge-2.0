import assert from 'node:assert/strict';
import en from '../messages/en.json' with {type: 'json'};
import zh from '../messages/zh-CN.json' with {type: 'json'};
import {translate} from './messages.ts';
import {pendingLevelText} from './alarm.ts';
import {readStateNote} from './readfail.ts';
import {deriveStatuses} from './status.ts';
const flat = (o: unknown, p = '', a: string[] = []): string[] => {
  if (Array.isArray(o)) { a.push(p + '[' + o.length + ']'); return a; }
  if (o && typeof o === 'object')
    for (const [k, v] of Object.entries(o)) flat(v, p ? p + '.' + k : k, a);
  else a.push(p);
  return a;
};
assert.deepEqual(flat(en).sort(), flat(zh).sort());
assert.equal(translate('en', 'header.factory'), 'Digital Factory');
assert.equal(translate('zh-CN', 'header.factory'), '数字工厂');
assert.equal(translate(undefined, 'header.factory'), '数字工厂');
assert.equal(pendingLevelText(3, 'en'), 'Threshold exceeded (11+, auto-handling unavailable)');
assert.equal(readStateNote('ok', false, 'fresh', 'en'), 'Reading normally');
const enItems = deriveStatuses({stale: true, now: 0, forwardLevel: 0, locale: 'en'});
assert.equal(enItems[0].name, 'PM Patrol');
assert.equal(enItems[0].label, 'Unknown');
const zhItems = deriveStatuses({stale: true, now: 0, forwardLevel: 0});
assert.equal(zhItems[0].name, 'PM 巡检');
console.log('i18n tests ok');

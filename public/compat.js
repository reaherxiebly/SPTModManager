(function (root) {
  'use strict';
  const cmpVer = (a, b) => { for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i] - b[i]; return 0; };
  function parseSptRange(text) {
    const label = String(text || '').trim();
    if (!label) return null;
    const ranges = [];
    for (let branch of label.split('||')) {
      const range = { min: null, max: null, minExclusive: false, maxExclusive: false };
      const lower = (v, exclusive = false) => { const c = range.min ? cmpVer(v, range.min) : 1; if (c > 0) { range.min = v; range.minExclusive = exclusive; } else if (!c) range.minExclusive ||= exclusive; };
      const upper = (v, exclusive = false) => { const c = range.max ? cmpVer(v, range.max) : -1; if (c < 0) { range.max = v; range.maxExclusive = exclusive; } else if (!c) range.maxExclusive ||= exclusive; };
      branch = branch.trim().replace(/(\d+(?:\.\d+){0,2})\s+-\s+(\d+(?:\.\d+){0,2})/g, '>=$1 <=$2');
      // 预发布 / 构建后缀（5.0.0-beta、5.0.0-BE1、>=5.0.0-0、+构建号）按同号正式版处理：已安装的测试构建也只识别到 x.y.z
      const token = /([~^]|>=|<=|>|<|=)?\s*[vV]?(\d+|[xX*])(?:\.(\d+|[xX*]))?(?:\.(\d+|[xX*]))?(?:-(?:[A-Za-z][0-9A-Za-z-]*|0)(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z.-]+)?/g;
      let end = 0, count = 0, m;
      while ((m = token.exec(branch))) {
        if (branch.slice(end, m.index).replace(/[\s,]+/g, '')) return null;
        end = token.lastIndex; count++;
        const parts = m.slice(2, 5), n = parts.findIndex(x => x === undefined || /^[xX*]$/.test(x));
        const length = n < 0 ? 3 : n;
        if (parts.slice(length).some(x => x !== undefined && !/^[xX*]$/.test(x))) return null;
        const v = parts.map(x => /^\d+$/.test(x || '') ? +x : 0), op = m[1] || '=';
        if (!length) { if (op !== '=') return null; continue; }
        const next = length < 2 ? [v[0] + 1, 0, 0] : [v[0], v[1] + 1, 0];
        if (op === '~' || op === '^') {
          lower(v);
          if (op === '~') upper(next, true);
          else { const i = v[0] ? 0 : v[1] ? 1 : length - 1; const hi = [...v]; hi[i]++; for (let j = i + 1; j < 3; j++) hi[j] = 0; upper(hi, true); }
        } else if (op === '>=') lower(v);
        else if (op === '>') lower(length < 3 ? next : v, length === 3);
        else if (op === '<') upper(v, true);
        else if (op === '<=') upper(length < 3 ? next : v, length < 3);
        else { lower(v); upper(length < 3 ? next : v, length < 3); }
      }
      if (!count || branch.slice(end).trim()) return null;
      ranges.push(range);
    }
    return { ...ranges[0], ranges, label };
  }
  function projectFamily(text) {
    const m = /^(\d+)\.(\d+)\.(\d+)(?:\s*-\s*[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]*)?$/.exec(text || '');
    if (m) return { version: m.slice(1).map(Number) };
    const family = /^(\d+)\.(\d+)\.x$/i.exec(text || '');
    return family ? { min: [+family[1], +family[2], 0], max: [+family[1], +family[2] + 1, 0] } : null;
  }
  // 与 compat.rs 一致：ranges 缺失或为空数组时回退到 min / max 本身
  const rangesOf = compat => (Array.isArray(compat.ranges) && compat.ranges.length ? compat.ranges : [compat]);
  function compatFits(compat, target) {
    if (!compat || !target) return null;
    const ranges = rangesOf(compat);
    if (!target.version) {
      // Knowing only the series cannot prove that the installed patch is supported.
      const possible = ranges.some(r => (!r.max || cmpVer(r.max, target.min) > 0 || (!r.maxExclusive && !cmpVer(r.max, target.min))) && (!r.min || cmpVer(r.min, target.max) < 0));
      return possible ? null : false;
    }
    return ranges.some(r => (!r.min || cmpVer(target.version, r.min) > 0 || (!r.minExclusive && !cmpVer(target.version, r.min))) && (!r.max || cmpVer(target.version, r.max) < 0 || (!r.maxExclusive && !cmpVer(target.version, r.max))));
  }
  // 同系列兼容级别（与 compat.rs 的 compat_level 一致）：SPT 同一 x.y 系列内的补丁版本通常互相兼容，
  // 'exact' = 覆盖目标补丁版本，'series' = 只覆盖同系列的其它补丁（目标只知道系列时也是它），
  // 'other' = 跨系列（如 4.0 / 5.0 的模组装到 4.1），null = 约束或目标未知
  function compatLevel(compat, target) {
    if (!compat || !target) return null;
    const ranges = rangesOf(compat);
    if (target.version && compatFits(compat, target) === true) return 'exact';
    const lo = target.version ? [target.version[0], target.version[1], 0] : target.min;
    const hi = target.version ? [target.version[0], target.version[1] + 1, 0] : target.max;
    if (!lo || !hi) return null;
    const hit = ranges.some(r => (!r.max || cmpVer(r.max, lo) > 0 || (!r.maxExclusive && !cmpVer(r.max, lo))) && (!r.min || cmpVer(r.min, hi) < 0));
    return hit ? 'series' : 'other';
  }
  // "4.1.5" / "4.1.x" / "v4.1.5" / "SPT 4.1.5" → "4.1.x"（与 compat.rs 的 series_label / norm_ver 一致，不要求从开头匹配）
  function seriesOf(text) {
    const m = /(\d+)\.(\d+)/.exec(String(text || ''));
    return m ? `${m[1]}.${m[2]}.x` : '';
  }
  const api = { cmpVer, parseSptRange, projectFamily, compatFits, compatLevel, seriesOf };
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.SptCompat = api;
})(typeof globalThis !== 'undefined' ? globalThis : this);

// 战绩与对局的演示数据，结构和后端 raid_records 的返回值一致。地址参数：
//   ?rec=none 没有存档；?rec=old 存档太旧；?rec=err 读取失败；?rec=new 只有没打过的存档；?rec=one 只有一个存档；?remote=1 上次连的是别的服务端
// 控制台里 REC.play() 模拟打完一局，REC.fix() 让读取失败的恢复。
(() => {
  'use strict';
  const Q = new URLSearchParams(location.search), core = window.__TAURI__.core, base = core.invoke, F = !Q.has('nofika');
  let mode = Q.get('rec') || 'ok', rev = 2;
  const sec = (m, d, h, mi) => new Date(2026, m - 1, d, h, mi).getTime() / 1000;
  const FOES = [['Паисий Понч', 'scav'], ['Васян Слеза', 'scav'], ['DrunkGeko', 'pmc'], ['Кайл Бобёр', 'scav'], ['Юлиан Крест', 'scav'], ['Nikto_77', 'pmc'], ['Жека Гром', 'snip'], ['Лёха Сыч', 'scav'], ['OldTimer', 'man'], ['Решала', 'boss'], ['Тёма Рыжий', 'grd'], ['Санёк Тихий', 'scav']];
  const GUNS = ['MPX', 'MPX', 'AK-74M', 'M4A1', 'MP-153'], PARTS = ['Head', 'Chest', 'Chest', 'Stomach', 'Head', 'LeftArm'];
  const kills = (n, from) => Array.from({ length: n }, (_, i) => { const f = FOES[(from + i * 5) % FOES.length]; return { name: f[0], kind: f[1], weapon: GUNS[(from + i) % 5], part: PARTS[(from + i * 2) % 6], distance: 5.4 + (from * 7 + i * 13) % 58, level: /pmc|man/.test(f[1]) ? 9 + i * 3 : 1, time: 197 + i * 143 }; });
  const it = (name, count, value) => ({ name, count, value });
  const LOOT = [it('显卡', 1, 214600), it('LEDX 皮肤透照仪', 1, 186300), it('军用电路板', 2, 71800), it('莫辛步枪瞄准镜', 1, 24500), it('卢布', 18420, 18420), it('凡士林', 1, 14948), it('螺栓', 3, 13200), it('AI-2 医疗包', 2, 7100), it('火柴', 1, 1450)];
  const GONE = [it('MPX 9x19 冲锋枪', 1, 107800), it('Salewa 急救包', 4, 75452), it('7N31 子弹', 118, 35400), it('Azimut 胸挂', 1, 30148), it('SFMP 背包', 1, 20000), it('Surv12 野战手术包', 0, 14460)];
  const raid = (start, map, len, out, n, from, m, x) => Object.assign({
    id: 'pmc-' + start, side: 'pmc', start, len: len * 60, map, out, kills: kills(n, from), count: n, ammoUsed: 40 + n * 9, ammoHit: 12 + n * 4, heads: 1, damage: 180 + n * 410, bodies: Math.max(0, n - 1), exp: 420 + n * 260, killer: null, waiting: false,
    money: m && { loot: m[0], pre: m[1], gain: m[2], lost: m[3], wear: m[4], net: m[2] - m[3] - m[4], items: LOOT.slice(0, m[5]), gone: GONE.slice(0, m[6]), unpriced: 0, est: null },
  }, x);
  const killer = (name, kind, weapon, part) => ({ killer: { name, kind, weapon, part, distance: 0, level: 0, time: 0 } });
  const best = raid(sec(12, 20, 21, 8), 'Shoreline', 33, 'ok', 5, 3, [288100, 505300, 301200, 9300, 21800, 7, 1]); best.money.est = sec(12, 20, 20, 57); best.money.unpriced = 2;
  const lost = raid(sec(12, 22, 20, 52), 'RezervBase', 18, 'dead', 3, 4, [14948, 583900, 14948, 268860, 0, 1, 6], killer('Жека Гром', 'snip', 'SV-98', 'Head')); lost.money.items = [LOOT[5]];
  const prof = (o, raids) => Object.assign({ key: `${o.end}/${o.id}`, role: o.end === (F ? 'headless' : 'main') ? 'user' : 'idle', headless: false, created: true, version: '4.1.5', achievementsAll: 53, raids }, o);
  const ends = F ? 'headless' : 'main';
  const list = [
    prof({ id: '6a0000000000000000000a01', end: ends, name: 'Kestrel', side: 'Usec', edition: 'unheard_edition', level: 27, exp: 517400, levelAt: 485000, nextAt: 535640, since: sec(9, 5, 20, 0), seconds: 310320, sessions: 143, survived: 97, deaths: 46, kills: 812, killsPmc: 214, killsScav: 598, heads: 276, streak: 14, far: 312.4, quests: 86, achievements: 19 }, [
      raid(sec(12, 22, 21, 40), 'bigmap', 31, 'ok', 7, 0, [552318, 612400, 598700, 41200, 28350, 9, 1]),
      lost,
      raid(sec(12, 21, 23, 15), 'Interchange', 36, 'ok', 11, 2, [421600, 540100, 455200, 18600, 33900, 8, 1]),
      raid(sec(12, 21, 22, 20), 'Woods', 27, 'ok', 2, 6, [96400, 0, 138200, 0, 0, 5, 0], { side: 'scav', id: 'scav-1' }), best,
      raid(sec(12, 20, 20, 31), 'factory4_day', 6, 'dead', 4, 8, null, killer('Nikto_77', 'pmc', 'AK-74M', 'Chest')), raid(sec(12, 19, 22, 44), 'Lighthouse', 38, 'ok', 9, 1), raid(sec(12, 19, 21, 50), '', 21, 'run', 0, 0),
      raid(sec(12, 18, 23, 2), 'bigmap', 29, 'ok', 6, 5), raid(sec(12, 18, 22, 10), 'laboratory', 14, 'dead', 2, 7, null, killer('', 'raid', '', '')), raid(sec(12, 17, 22, 10), 'Sandbox', 0, 'mia', 2, 7),
    ]),
    prof({ id: '6b02d3f18a4e7c9912ab30de', end: ends, name: 'Marlow', side: 'Bear', edition: 'standard', level: 8, exp: 41693, levelAt: 39936, nextAt: 51204, since: sec(12, 1, 20, 0), seconds: 3960, sessions: 5, survived: 4, deaths: 1, kills: 32, killsPmc: 5, killsScav: 27, heads: 11, streak: 9, far: 38.6, quests: 11, achievements: 1 }, [
      raid(sec(12, 12, 3, 25), 'bigmap', 21, 'ok', 5, 0, [215300, 592200, 231800, 30200, 11400, 6, 1]), raid(sec(12, 12, 0, 13), 'bigmap', 18, 'dead', 9, 2, [0, 587200, 0, 146400, 0, 0, 5], killer('Феликс Легкий', 'snip', 'RGD-5', '')), raid(sec(12, 7, 7, 49), 'Sandbox', 14, 'ok', 8, 4),
    ]),
    prof({ id: '6a0000000000000000000a04', end: 'main', name: 'Tern', side: 'Usec', edition: 'standard', level: 1, exp: 0, levelAt: 0, nextAt: 1000, since: sec(12, 22, 12, 0), seconds: 0, sessions: 0, survived: 0, deaths: 0, kills: 0, killsPmc: 0, killsScav: 0, heads: 0, streak: 0, far: 0, quests: 0, achievements: 0 }, []),
  ];
  const view = () => {
    if (mode === 'none' || mode === 'old' || mode === 'err') return { state: mode, error: mode === 'err' ? '存档内容读不出来，可能正在写入' : '', profiles: [], rev };
    return { state: 'ok', error: '', rev, remote: Q.has('remote') ? '192.168.1.20:6969' : '', profiles: JSON.parse(JSON.stringify(mode === 'new' || Q.has('svleft') ? list.slice(2) : mode === 'one' ? list.slice(0, 1) : list)) };
  };
  core.invoke = async (cmd, args) => {
    if (cmd === 'raid_records') { await new Promise(r => setTimeout(r, mode === 'err' ? 700 : 250)); return view(); }
    const r = await base(cmd, args);
    if (cmd === 'procs') r.recordsRev = rev;
    return r;
  };
  window.REC = {
    play() { const p = list[0], at = p.raids[0].start + 3600; p.raids.unshift(raid(at, 'TarkovStreets', 24, 'ok', 13, 1, [90000, 500000, 120000, 5000, 1000, 3, 1])); p.sessions++; p.survived++; p.kills += 13; rev++; },
    fix() { mode = 'ok'; rev++; },
  };
})();

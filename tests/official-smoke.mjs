// Optional real CLS test. Only initialize, inspect status and shut down.
// No account commands, document paths, text, or suggestion requests.
import { mkdtempSync, mkdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import assert from 'node:assert/strict';
import { start } from './rpc.mjs';

mkdirSync('.work',{recursive:true});
const dir=mkdtempSync(resolve('.work','smoke-'));
const env={PATH:process.env.PATH,SystemRoot:process.env.SystemRoot,HOME:dir,USERPROFILE:dir,
  APPDATA:dir,LOCALAPPDATA:dir,XDG_CONFIG_HOME:dir,XDG_CACHE_HOME:dir,TMP:dir,TEMP:dir};
const {host,close}=start(env);
try {
  host.notify('winc/initialize',{version:'0.4.390',protocol:1,settings:{},workspace:null,folders:[]});
  host.notify('winc/action',{action:'account'});
  const menu=await host.wait('winc/showPick');
  host.result(menu.id,null);
  const status=await host.wait('winc/setStatus',0,m=>/未登录|就绪|未连接|服务拒绝/.test(m.params.text),20000);
  assert.match(status.params.text,/未登录|就绪/,'CLS did not reach an account state');
  const from=host.log.length;
  host.notify('winc/action',{action:'account'});
  const details=await host.wait('winc/showPick',from);
  const info=details.params.items[4];
  const expected=JSON.parse(readFileSync('server/package.json','utf8')).dependencies['@github/copilot-language-server'];
  assert(info.label.endsWith(' '+expected));
  host.result(details.id,null);
  console.log('PASS official CLS',info.label,status.params.text);
} finally {
  await close();
}

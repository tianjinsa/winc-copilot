// Exercise installation without modifying the user's npm prefix or PATH.
import assert from 'node:assert/strict';
import {mkdirSync,mkdtempSync,writeFileSync,readFileSync,symlinkSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,dirname,resolve} from 'node:path';
import {start} from './rpc.mjs';

const manifest=JSON.parse(readFileSync('plugins/copilot-suggestions/plugin.json','utf8'));
const install=manifest.contributes.commands.find(c=>c.id===manifest.requires[0].install);
assert.equal(manifest.requires[0].fallback,'copilot-language-server');
assert.equal(install.in,'terminal');
assert.equal(install.cwd,'${plugin:dir}');
assert(install.confirm && !install.when.remote);
assert.deepEqual(install.requires.map(r=>r.program),['node','npm']);
assert.deepEqual(manifest.main.platforms,['windows','macos','linux']);
assert(!manifest.contributes.languageServers);
for(const [os,command] of Object.entries(install.command)) {
  const npm=os==='windows'?'npm.cmd':'npm';
  assert.equal(command.replaceAll('"',''),npm+' install -g --omit=optional @github/copilot-language-server');
  assert(manifest.permissions.some(p=>p.command===npm));
}

const win=process.platform==='win32';
const home=mkdtempSync(join(tmpdir(),'cls 测试 #'));
const prefix=join(home,'custom global');
const bin=win?prefix:join(prefix,'bin');
const js=join(win?prefix:join(prefix,'lib'),'node_modules/@github/copilot-language-server/dist/language-server.js');
const shim=join(bin,win?'copilot-language-server.cmd':'copilot-language-server');
const env={HOME:home,USERPROFILE:home,APPDATA:home,SystemRoot:process.env.SystemRoot,PATH:home};
const doc={document:5,revision:0,text:'fn main() {}',path:join(home,'a #%.rs'),language:'rust'};
async function run(extra,settings,test) {
  const {host,close}=start({...env,...extra});
  try {
    host.notify('winc/initialize',{protocol:1,version:'0.4.390',settings});
    host.notify('winc/documentOpened',doc);
    host.notify('winc/activeEditorChanged',doc);
    await test(async text=>(await host.wait('winc/setStatus',0,m=>m.params.text.includes(text),8000)).params.tooltip);
  } finally { await close(); }
}
try {
  await run({NPM_CONFIG_PREFIX:prefix},{nodePath:process.execPath},async status=>{
    assert.match(await status('未连接'),/Node.js.*npm/);
    mkdirSync(dirname(js),{recursive:true});
    mkdirSync(bin,{recursive:true});
    writeFileSync(js,'require('+JSON.stringify(resolve('tests/preview-server.js'))+');\n',{mode:0o755});
    if(win) writeFileSync(shim,'@exit /b 1\r\n');
    else symlinkSync(js,shim);
    await status('就绪');
  });
  await run({PATH:bin},{nodePath:process.execPath},status=>status('就绪'));
  await run({},{serverPath:js},async status=>assert.match(await status('未连接'),/nodePath/));
  await run({},{serverPath:shim,nodePath:process.execPath},status=>status('就绪'));
  // Query npm outside PATH's CLS directory, including spaces and Unicode.
  const tools=join(home,'tools');
  mkdirSync(tools);
  writeFileSync(join(tools,win?'npm.cmd':'npm'),
    win?'@"%TEST_NODE%" -p "process.env.TEST_PREFIX"\r\n':'#!/bin/sh\necho "$TEST_PREFIX"\n',{mode:0o755});
  await run({PATH:tools,TEST_NODE:process.execPath,TEST_PREFIX:prefix},{nodePath:process.execPath},status=>status('就绪'));
  console.log('PASS missing Node/npm, custom global prefix, live rediscovery, PATH and manual npm entry');
} finally { rmSync(home,{recursive:true,force:true,maxRetries:3}); }

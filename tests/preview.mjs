import {mkdirSync,mkdtempSync,readFileSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {start,binary} from './rpc.mjs';

const path=resolve('tests/nes-preview.cpp');
const settings={serverPath:resolve('tests/preview-server.js'),nodePath:process.execPath};
if (process.argv[3]) {
  mkdirSync('.work',{recursive:true});
  const caller=resolve(mkdtempSync(resolve('.work','jump-')),'caller.cpp');
  writeFileSync(caller,'int make_tmp = 0;\n');
  for (const scenario of [{},{away:true},{origin:caller}]) {
    const output=execFileSync(resolve(process.argv[3]),['copilot_process_roundtrip','--nocapture'],{
      input:JSON.stringify({binary,path,settings,...scenario}),encoding:'utf8',windowsHide:true,timeout:20000,
      env:{...process.env,WINC_TEST_JUMP_SOURCE:scenario.origin??''}
    });
    assert.match(output,/1 passed/);
  }
  assert.equal(readFileSync(caller,'utf8'),'int make_tmp = 0;\n');
  console.log('PASS Winc dev host and live plugin process, offline C++ suggestion, Esc, Tab and Undo');
  console.log('PASS Winc dev offscreen suggestion survives the first Tab and delayed selection events');
  console.log('PASS Winc dev typing, cross-file link click, native preview and explicit acceptance');
}
const {child,host,close}=start(process.env);
try {
  const point={line:6,column:10};
  const doc={document:55,revision:0,path,text:readFileSync(path,'utf8'),language:'cpp',
    remote:null,readOnly:false,selections:[{start:point,end:point}]};
  host.notify('winc/initialize',{version:'0.4.390',protocol:1,settings});
  host.notify('winc/documentOpened',doc);
  host.notify('winc/activeEditorChanged',doc);
  host.notify('winc/selectionChanged',{...doc,visibleLines:{start:1,end:10}});
  await host.wait('winc/setStatus',0,v=>v.params.text.includes('就绪'));
  host.notify('winc/action',{action:'next'});
  for(let i=0;i<2;i++){
    const get=await host.wait('winc/getEditor',host.log.length);
    host.result(get.id,doc);
  }
  const note=await host.wait('winc/setEditSuggestion');
  const start={line:9,column:11};
  assert.deepEqual(note.params,{document:55,revision:0,
    range:{start,end:{line:9,column:16}},text:'make_tmp'});
  assert.equal(note.id,undefined);
  assert.equal(host.messages('winc/showPick').length,0);
  assert.equal(host.messages('winc/applyEdit').length,0);
  host.notify('winc/editSuggestionDismissed',{document:55,position:start,reason:'escape'});
  assert.equal(host.messages('winc/setGhostText').length,0);
  await close();
  console.log('PASS installed binary with isolated C++ preview fixture');
} finally {
  if (child.exitCode===null)child.kill();
}

// Optional sandbox fixture for previewing the C++ replacement in Winc.
// No network, login, disk writes, telemetry, or suggestions for other files.
const {readFileSync}=require('node:fs');
const {join}=require('node:path');
const {fileURLToPath}=require('node:url');
const fixture=join(__dirname,'nes-preview.cpp');
const normalize=s=>s.replaceAll('\r\n','\n').trimEnd();
const expected=normalize(readFileSync(fixture,'utf8'));
const lines=expected.split('\n');
const line=lines.findIndex(s=>s.includes('asdsf'));
const range={start:{line,character:0},end:{line,character:lines[line].length}};
let target;

import('./rpc.mjs').then(({Wire})=>{
  const rpc=new Wire(process.stdin,process.stdout);
  rpc.on('msg',({method,id,params})=>{
    rpc.log.length=0;
    const d=params?.textDocument;
    switch (method) {
      case 'initialize':
        return rpc.result(id,{serverInfo:{name:'Local preview mock',version:'offline-demo'},
          capabilities:{textDocumentSync:2}});
      case 'initialized':
        return rpc.notify('didChangeStatus',{kind:'Normal',message:'离线预览，仅响应 nes-preview.cpp，不连接 GitHub'});
      case 'textDocument/didOpen':
        if (fileURLToPath(d.uri).toLowerCase()===fixture.toLowerCase() && normalize(d.text)===expected) {
          target={uri:d.uri,version:d.version};
        }
        return;
      case 'textDocument/didChange':
      case 'textDocument/didClose':
        if (d.uri===target?.uri)target=undefined;
        return;
      case 'textDocument/copilotInlineEdit':
        if(target && d.uri===target.uri && d.version===target.version)
          return rpc.result(id,{edits:[{textDocument:target,range,text:lines[line].replace('asdsf','make_tmp')}]});
        return rpc.result(id,{edits:[]});
      case 'textDocument/inlineCompletion': return rpc.result(id,{items:[]});
      case 'textDocument/copilotSuggest': {
        // The headless Winc test edits this temporary file to trigger a jump.
        const origin=process.env.WINC_TEST_JUMP_SOURCE;
        if (target && origin && fileURLToPath(d.uri).toLowerCase()===origin.toLowerCase()) {
          const item={range,text:lines[line].replace('asdsf','make_tmp')};
          return rpc.result(id,{suggestion:{kind:'jump',presentation:'jump',target,items:[item]}});
        }
        return rpc.result(id,{});
      }
      case 'signIn':
      case 'signOut': return rpc.error(id,-32601,'离线演示不支持账户操作');
      case 'exit': return process.exit(0);
      default: if(id!=null)rpc.result(id,null);
    }
  });
});

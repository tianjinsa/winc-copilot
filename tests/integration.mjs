import assert from 'node:assert/strict';
import { readFileSync, mkdtempSync, mkdirSync, writeFileSync, rmSync, symlinkSync, realpathSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { createServer } from 'node:net';
import { once } from 'node:events';
import { resolve, join } from 'node:path';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { tmpdir } from 'node:os';
import { Wire, start, delay, capabilities } from './rpc.mjs';

const win = process.platform === 'win32';
const root=resolve('tests','样例 #1');
const other=resolve('tests','second');
const path=join(root,'main.rs');
const uri=pathToFileURL(path).href;
const pipe = (win ? '\\\\.\\pipe\\' : tmpdir()+'/')+'winc-cls-test-'+process.pid;
const listener=createServer();
listener.listen(pipe);
await once(listener,'listening');
const connected=once(listener,'connection');
const {child,host:w,close}=start({...process.env,WINC_MOCK_PIPE:pipe});
const ACCEPT='github.copilot.didAcceptCompletionItem';
const EDIT='github.copilot.didAcceptNextEditSuggestionItem';
const IGNORE='github.copilot.didIgnoreNextEditSuggestionItem';
const REJECT='github.copilot.didRejectNextEditSuggestionItem';
const FINISH='github.copilot.finishDeviceFlow';
const unified='textDocument/copilotSuggest',inline='textDocument/inlineCompletion',nes='textDocument/copilotInlineEdit';
const exe='workspace/executeCommand',change='textDocument/didChange',open='textDocument/didOpen';
const ghost='winc/setGhostText',native='winc/setEditSuggestion',pick='winc/showPick';
const settings={serverPath:resolve('tests/mock-server.js'),nodePath:process.execPath,debounceMs:110};
const wp=(line,column)=>({line,column}), pos=(line,character)=>({line,character});
const at=(a,b,c=a,d=b)=>({start:pos(a,b),end:pos(c,d)});
const selection=(a,b)=>[{start:wp(a,b),end:wp(a,b),reversed:false}];
const cursor=(line,col)=>selection(line,col);
const cmd=(id,command=EDIT)=>({title:'Accept',command,arguments:[id]});
const file=(id,name,language,text)=>({document:id,revision:0,path:join(root,name),remote:null,language,readOnly:false,text,selections:cursor(1,1)});
let doc=file(1,'main.rs','rust','😀f\r\nlet old = 1;\r\n');
doc.selections=cursor(1,3);
const key=()=>({uri:pathToFileURL(doc.path).href,version:doc.revision});
let server, socket;
let h=0, c=0;
const checkpoint=()=>{h=w.log.length;c=server?.log.length||0;};
const host=(method,p={})=>w.notify('winc/'+method,p);
const action=action=>host('action',{action,context:{source:'key',target:'editor',path:doc.path}});
const focus=(d)=>{ doc=d;host('activeEditorChanged',{document:doc.document,revision:doc.revision,path:doc.path,language:doc.language});sel(); };
const sel=()=>host('selectionChanged',{document:doc.document,revision:doc.revision,selections:doc.selections,visibleLines:{start:1,end:8}});
const typed=(text,col,reverse=false)=>{
  doc.revision++;
  doc.text=text;
  doc.selections=cursor(1,col);
  if(reverse)sel();
  host('documentChanged',{document:doc.document,revision:doc.revision,text});
  if(!reverse)sel();
};
const editor=async (from=h,response=doc)=>{
  const get=await w.wait('winc/getEditor',from);
  const result={...response};
  if(!get.params.text)delete result.text;
  w.result(get.id,result);
  return get;
};
const manual=async (mode='next')=>{
  checkpoint();action(mode);
  const request=await editor();
  assert.equal(request.params.text,true);
  return server.wait(mode==='next'?nes:inline,c);
};
const editResult=(id,text,range=at(1,4,1,7),target=key())=>({edits:[{range,text,textDocument:target,command:cmd(id)}]});
const showEdit=async (id,text)=>{
  const msg=await w.wait(native,h,v=>v.params.range!=null);
  assert.equal(msg.id,undefined,'a suggestion is a notification');
  const show=await server.wait('textDocument/didShowInlineEdit',c,v=>v.params.item.command.arguments[0]===id);
  assert.equal(show.params.item.text,text,'feedback must retain the original CLS item');
  assert.equal(show.params.viewKind,'inlineDiff');
  assert.equal(w.messages(ghost,h).length,0);
  return msg;
};
const sendEdit=async (id,text,range,target)=>{
  const req=await manual();
  assert.deepEqual(req.params.textDocument,key());
  h=w.log.length;
  server.result(req.id,editResult(id,text,range,target));
  assert.equal((await editor()).params.text,false);
  return showEdit(id,text);
};
const feedback=(id,command,from=c)=>server.wait(exe,from,v=>v.params.command===command && v.params.arguments[0]===id);
const noPredictions=(from=c)=>assert(!server.log.slice(from).some(v=>[unified,inline,nes].includes(v.method)),'unexpected suggestion request');
const ok=s=>console.log('PASS',s);
const editParams=(start,end,text)=>({document:doc.document,revision:doc.revision,range:{start,end},text});
// With -WincHost the actual Winc decoder and key handler consume the plugin
// output, assert the resulting document/undo history, and generate the callback.
function replay(message,{expected,away=false,clear,dismissed='escape'}={}) {
  const accept=expected!==undefined;
  const event={method:'winc/editSuggestion'+(accept?'Accepted':'Dismissed'),
    params:{document:doc.document,position:message.params.range.start,...(accept?{}:{reason:dismissed})}};
  if (process.argv[3]) {
    const out=execFileSync(resolve(process.argv[3]),['replay_copilot_suggestion','--nocapture'],{
      encoding:'utf8',input:JSON.stringify({doc,message,expected,away,clear,dismissed}),windowsHide:true,timeout:10000
    });
    assert.match(out,/1 passed/);
    if (clear) return;
    const actual=JSON.parse(out.match(/WINC_EVENT=([^\r\n]+)/)[1]);
    assert.equal(actual.method,event.method);
    assert.deepEqual(actual.params,event.params);
    return actual;
  }
  return event;
}
const finishEdit=async (id,msg,expected)=>{
  const event=replay(msg,{expected});
  w.send(event);
  await feedback(id,expected===undefined?REJECT:EDIT);
  return event;
};
const timeout=setTimeout(()=>{console.error('test exceeded 45s');child.kill();process.exit(1);},45000);
try {
  w.send({method:'winc/initialize',params:{protocol:1,version:'0.4.390',workspace:{path:root,remote:null},
    folders:[{path:other},{path:root},{path:null,remote:{host:'ssh'}}],settings}},true);
  assert.equal((await w.wait('winc/watchSelection')).params.enabled,true);
  w.send({id:550,method:'unknown',params:{}});
  assert.equal((await w.wait(550)).error.code,-32601);
  host('documentOpened',doc);
  focus(doc);
  [socket]=await connected;
  server=new Wire(socket,socket);
  server.on('msg',m=>{
    if (m.method===exe && m.params.command!==FINISH) server.result(m.id,null);
    if (m.method==='shutdown') server.result(m.id,null);
  });
  const init=await server.wait('initialize');
  assert.equal(init.params.initializationOptions.editorInfo.name,'Winc');
  assert.equal(init.params.initializationOptions.editorPluginInfo.name,'Copilot Suggestions');
  assert.equal(init.params.rootUri,pathToFileURL(root).href);
  assert.equal(init.params.workspaceFolders.length,2);
  server.send({id:init.id,result:{serverInfo:{name:'Mock',version:'1.583.0'},
    capabilities}},true);
  await server.wait('workspace/didChangeConfiguration');
  assert.deepEqual(server.log.slice(0,3).map(m=>m.method),['initialize','initialized','workspace/didChangeConfiguration']);
  server.notify('didChangeStatus',{kind:'Error',message:'You are not signed into GitHub.'});
  await w.wait('winc/setStatus',0,m=>m.params.text?.includes('未登录'));
  typed('😀fu\r\nlet old = 1;\r\n',4);
  await delay(160);
  assert.equal(server.messages(open).length,0);
  noPredictions();
  assert.equal(server.messages('signIn').length,0);
  ok('framing, initialize, account gating, inactive and remote folders');

  checkpoint();action('account');
  w.result((await w.wait(pick,h)).id,{index:1});
  const login=await server.wait('signIn',c);
  h=w.log.length;
  server.result(login.id,{userCode:'USER-CODE',command:{command:FINISH,arguments:[]}});
  const device=await w.wait(pick,h);
  assert(device.params.placeholder.includes('USER-CODE'));
  assert.equal(server.messages(exe).length,0);
  w.result(device.id,{index:0});
  const finish=await server.wait(exe,c);
  assert.equal(finish.params.command,FINISH);
  server.result(finish.id,null);
  server.notify('didChangeStatus',{kind:'Normal',message:'Ready',busy:false});
  const initial=(await server.wait(open,c)).params.textDocument;
  assert.equal(initial.uri,uri);
  assert.equal(initial.version,1);
  assert.equal(initial.languageId,'rust');
  assert.equal(initial.text,doc.text);
  assert.equal((await server.wait('textDocument/didFocus',c)).params.textDocument.uri,uri);
  await delay(150);noPredictions();
  ok('explicit mock device flow, versioned didOpen and didFocus, idle silence');

  checkpoint();
  doc.text='😀fun\r\nlet old = 1;\r\n';doc.revision=2;doc.selections=cursor(1,5);
  host('documentChanged',{document:1,revision:2,baseRevision:1,changes:[
    {start:wp(1,4),end:wp(1,4),text:'n'}]});
  sel();
  const delta=await server.wait(change,c);
  assert.deepEqual(delta.params.contentChanges[0],{range:at(0,4),text:'n'});
  typed('😀func\r\nlet old = 1;\r\n',6,true);
  const req=await server.wait(unified,c);
  assert.equal(server.messages(unified,c).length,1);
  assert.deepEqual(req.params.position,pos(0,6));
  assert.deepEqual(req.params.textDocument,key());
  assert.deepEqual(req.params.include,{completions:true,edits:true});
  assert.equal(req.params.reason,'typing');
  assert(!server.messages(inline,c).length && !server.messages(nes,c).length);
  const item={text:'function()',range:at(0,2,0,6),command:cmd('g1',ACCEPT),ghostTextLayout:{segments:[{text:'tion()',skip:false}]}};
  server.result(req.id,{suggestion:{kind:'completion',presentation:'ghostText',target:key(),items:[item]}});
  assert.equal((await editor()).params.text,false);
  const shown=await w.wait(ghost,h);
  assert.deepEqual(shown.params,{document:1,revision:3,position:wp(1,6),text:'tion()'});
  assert.deepEqual((await server.wait('textDocument/didShowCompletion',c)).params.item,item);
  assert.equal(server.messages(exe,c).length,0);
  host('ghostTextAccepted',{document:1,position:wp(1,6)});
  await feedback('g1',ACCEPT);
  checkpoint();typed('😀function()\r\nlet old = 1;\r\n',12);
  const post=await server.wait(unified,c);
  assert.equal(post.params.reason,'postAccept');
  assert.deepEqual(post.params.include,{completions:false,edits:true});
  server.result(post.id,{});
  ok('UTF-16 incremental batch, reordered selection, debounce, true ghost, acceptance and postAccept');

  const manualReq=await manual('complete');
  assert.equal(manualReq.params.context.triggerKind,1);
  h=w.log.length;
  server.result(manualReq.id,{items:[{insertText:' {}',range:at(0,12),command:cmd('g2',ACCEPT)}]});
  await editor();
  assert.equal((await w.wait(ghost,h)).params.text,' {}');
  host('ghostTextDismissed',{document:1,position:wp(1,12),reason:'escape'});
  await delay(170);
  assert.equal(server.messages(exe,c).length,0);
  ok('manual completion and Esc without acceptance');

  checkpoint();
  typed('😀fun\r\nlet old = 1;\r\n',5);
  const old=await server.wait(unified,c);
  const staleKey=key();
  checkpoint();
  typed('😀func\r\nlet old = 1;\r\n',6);
  assert.equal((await server.wait('$/cancelRequest',c)).params.id,old.id);
  const fresh=await server.wait(unified,c);
  server.result(old.id,{suggestion:{kind:'edit',presentation:'diff',target:staleKey,items:[{text:'stale',range:at(1,4,1,7),command:cmd('stale')}] }});
  await feedback('stale',IGNORE);
  assert.equal(w.messages(native,h).length,0);
  server.result(fresh.id,{suggestion:{kind:'edit',presentation:'diff',target:key(),items:[{text:'new',range:at(1,4,1,7),command:cmd('r1')}] }});
  await editor();
  const diff=await showEdit('r1','new');
  assert.deepEqual(diff.params,editParams(wp(2,5),wp(2,8),'new'));
  assert.equal(w.messages(pick,h).length,0);
  checkpoint();
  host('ghostTextAccepted',{document:1,position:wp(2,5)});
  host('editSuggestionAccepted',{document:2,position:wp(2,5)});
  host('editSuggestionDismissed',{document:1,position:wp(1,6),reason:'escape'});
  await delay(60);
  assert.equal(server.messages(exe,c).length,0,'unrelated callback consumed an edit');
  const accepted=await finishEdit('r1',diff,'😀func\r\nlet new = 1;\r\n');
  w.send(accepted);
  host('editSuggestionDismissed',{...accepted.params,reason:'stale'});
  typed('😀func\r\nlet new = 1;\r\n',6,true);
  const afterEdit=await server.wait(unified,c);
  assert.equal(afterEdit.params.reason,'postAccept');
  assert.deepEqual(afterEdit.params.include,{completions:false,edits:true});
  server.result(afterEdit.id,{});
  assert.equal(server.messages(exe,c).length,1);
  assert.equal(w.messages(native,h).length,0);
  ok('stale result ignored, native replacement, matched callbacks only, once-only feedback and postAccept');

  const ins=await sendEdit('ins','mut ',at(1,4));
  assert.deepEqual(ins.params,editParams(wp(2,5),wp(2,5),'mut '));
  await finishEdit('ins',ins,'😀func\r\nlet mut new = 1;\r\n');
  checkpoint();
  typed('😀func\r\nlet mut new = 1;\r\n',6);
  server.result((await server.wait(unified,c)).id,{});
  const del=await sendEdit('del','',at(1,4,1,8));
  assert.deepEqual(del.params,editParams(wp(2,5),wp(2,9),''));
  await finishEdit('del',del,'😀func\r\nlet new = 1;\r\n');
  checkpoint();
  typed('😀func\r\nlet new = 1;\r\n',6);
  server.result((await server.wait(unified,c)).id,{});
  const reject=await sendEdit('reject','',at(1,4,1,7));
  checkpoint();
  const deniedEvent=await finishEdit('reject',reject);
  w.send(deniedEvent);
  await delay(60);
  assert.equal(server.messages(exe,c).length,1);
  assert.equal(w.messages(native,h).length,0);
  ok('native insertion and deletion, empty replacement, Escape rejects exactly once');

  for(const reason of ['stale','replaced']) {
    const msg=await sendEdit(reason+'-host','name');
    checkpoint();
    w.send(replay(msg,{dismissed:reason}));
    await feedback(reason+'-host',IGNORE);
    assert.equal(w.messages(native,h).length,0,'host already cleared its own preview');
  }
  const clearing=await sendEdit('clear','new_name');
  checkpoint();
  doc.selections=cursor(1,4);sel();
  const clear=await w.wait(native,h);
  assert.deepEqual(clear.params,{document:1,revision:doc.revision,range:null});
  await feedback('clear',IGNORE);
  replay(clearing,{clear});
  host('editSuggestionAccepted',{document:1,position:clearing.params.range.start});
  const moved=await server.wait(unified,c);
  assert.equal(moved.params.reason,'caretMove');
  assert.deepEqual(moved.params.include,{completions:false,edits:true});
  assert.equal(server.messages(exe,c).length,1);
  server.result(moved.id,{});
  doc.selections=cursor(1,6);sel();
  ok('implicit host dismissals, explicit range:null on invalidation, no late accept, caret-only request');

  const race=await manual();
  h=w.log.length;
  server.result(race.id,editResult('race','name'));
  await editor(h,{...doc,revision:doc.revision+1});
  await feedback('race',IGNORE);
  assert.equal(w.messages(native,h).length,0);
  const moving=await manual('complete');
  h=w.log.length;
  server.result(moving.id,{items:[{insertText:'never',range:at(0,6),command:cmd('never',ACCEPT)}]});
  await editor(h,{...doc,selections:cursor(1,4)});
  await delay(130);
  assert.equal(w.messages(ghost,h).length,0);
  ok('active revision and cursor rechecked immediately before display');

  const manifest=JSON.parse(readFileSync('plugins/copilot-suggestions/plugin.json','utf8'));
  assert.equal(manifest.winc,'>=0.4.390');
  assert(manifest.permissions.includes('edit'));
  assert(!manifest.permissions.includes('keys'));
  assert.equal(manifest.id,'tianjinsa.copilot-suggestions');
  const cargoVersion=readFileSync('Cargo.toml','utf8').match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  assert(cargoVersion);
  assert.equal(manifest.version,cargoVersion);
  assert.deepEqual(manifest.contributes.keybindings.map(b=>b.key),['ctrl+alt+i','ctrl+alt+n']);
  const eol=await sendEdit('eol',' // end',at(0,6));
  assert.deepEqual(eol.params,editParams(wp(1,6),wp(1,6),' // end'));
  checkpoint();
  host('selectionChanged',{...doc,visibleLines:{start:2,end:3}});
  sel();
  host('appearanceChanged',{dark:false});
  await delay(100);
  assert(!w.log.slice(h).length);
  noPredictions();
  assert(!server.messages('textDocument/didShowInlineEdit',c).length);
  await finishEdit('eol',eol);
  const multi=await sendEdit('multi','foo()\nlet result = 5',at(0,2,1,11));
  assert.deepEqual(multi.params,editParams(wp(1,3),wp(2,12),'oo()\nlet result = 5'));
  await finishEdit('multi',multi,'😀foo()\r\nlet result = 5;\r\n');
  ok('editor-owned scroll and theme, caret NES never becomes a second ghost, multiline CRLF edit');

  const pending=await manual('complete');
  const mainDoc=doc;
  const denied=file(2,'ignored.min.js','javascript','secret');
  checkpoint();host('documentOpened',denied);focus(denied);
  assert.equal((await server.wait('$/cancelRequest',c)).params.id,pending.id);
  server.result(pending.id,{items:[{insertText:'never',command:cmd('skip',ACCEPT)}]});
  typed('secret2',2);
  const md=file(3,'notes.md','markdown','private');host('documentOpened',md);focus(md);typed('private2',3);
  const envrc=file(503,'.envrc','shell','export MOCK_TOKEN=ENVRC_SECRET');
  host('documentOpened',envrc);focus(envrc);typed('export MOCK_TOKEN=ENVRC_SECRET_EDIT',2);
  action('complete');action('next');
  await delay(180);
  assert.equal(server.messages(open,c).length,0);
  assert.equal(server.messages(change,c).length,0);
  assert(!JSON.stringify(server.log).includes('private2'));
  assert(!JSON.stringify(server.log).includes('secret2'));
  assert(!JSON.stringify(server.log).includes('ENVRC_SECRET'));
  assert(!JSON.stringify(server.log).includes('.envrc'));
  assert(!w.messages(ghost,h).length);
  noPredictions();
  focus(mainDoc);
  await server.wait('textDocument/didFocus',c,m=>m.params.textDocument?.uri===uri);
  host('documentClosed',{document:503});
  ok('document switch, late response, language allow, .envrc and compound suffix deny, no content leak');

  // Use an isolated repository fixture. No real secrets or network requests.
  const tempRoot=mkdtempSync(join(tmpdir(),"winc-privacy #%' -"));
  // Exercise a lowercase Windows drive even when the runner's TEMP is
  // uppercase. Rust's url::Url normalizes drive letters to uppercase;
  // Node's pathToFileURL preserves the original spelling.
  const privacyRoot=win?tempRoot.replace(/^[A-Z]:/,s=>s.toLowerCase()):tempRoot;
  try {
    mkdirSync(join(privacyRoot,'.git'));
    mkdirSync(join(privacyRoot,'src'));
    mkdirSync(join(privacyRoot,'.ssh'));
    writeFileSync(join(privacyRoot,'.ssh','fixture.rs'),'SYNTHETIC');
    symlinkSync(join(privacyRoot,'.ssh'),join(privacyRoot,'alias'),win?'junction':'dir');
    const rules=join(privacyRoot,'.gitignore');
    writeFileSync(rules,'*.private.rs\nignored/\n!ignored/keep.rs\n');
    writeFileSync(join(privacyRoot,'.copilot-suggestions-ignore'),'src/project.rs\n!.env.production\n!src/log.private.rs\n');
    const privateFile=(id,name,language='rust')=>({...file(id,name,language,'NEVER_SYNC_PRIVACY_'+id),path:join(privacyRoot,name)});
    checkpoint();
    for(const protectedDoc of [
      privateFile(510,'.env.production','shell'),
      privateFile(511,'id_ed25519','shell'),
      privateFile(512,'src/project.rs'),
      privateFile(513,'src/log.private.rs'),
      privateFile(514,'ignored/keep.rs'),
      privateFile(515,'.npmrc','shell'),
      privateFile(517,'alias/fixture.rs'),
    ]) {
      host('documentOpened',protectedDoc);focus(protectedDoc);
      await w.wait('winc/setStatus',h,m=>m.params.id==='privacy' && m.params.text?.includes('已保护'));
      typed('NEVER_SYNC_PRIVACY_EDIT_'+protectedDoc.document,2);
      action('complete');action('next');
      host('documentClosed',{document:protectedDoc.document});
    }
    await delay(180);
    assert(!JSON.stringify(server.log.slice(c)).includes('NEVER_SYNC_PRIVACY'));
    assert.equal(server.messages(open,c).length,0);
    assert.equal(server.messages(change,c).length,0);
    noPredictions();
    // A file becomes excluded after it was synchronized. Pending requests
    // must be cancelled and the document closed before subsequent edits.
    const live={...file(516,'live.rs','rust','let live = 1;'),path:join(privacyRoot,'live.rs')};
    // Compare the actual decoded file identity, not the URL spelling:
    // Node and Rust may serialize drive letters, escape characters and
    // Windows temporary directory aliases differently. The fixture exists,
    // so a wrong document or malformed URI still fails immediately.
    writeFileSync(live.path,live.text);
    checkpoint();host('documentOpened',live);focus(live);
    const opened=await server.wait(open,c);
    const liveUri=opened.params.textDocument.uri;
    assert.equal(opened.params.textDocument.text,live.text);
    assert.equal(realpathSync.native(fileURLToPath(liveUri)),realpathSync.native(live.path),
      'didOpen URI must refer to the exact live fixture: '+liveUri+' vs '+pathToFileURL(live.path).href);
    if(liveUri!==pathToFileURL(live.path).href)
      console.log('Privacy fixture URI normalized:',liveUri,'vs',pathToFileURL(live.path).href);
    const liveRequest=await manual('complete');
    checkpoint();writeFileSync(rules,'*.private.rs\nlive.rs\n');
    typed('NEVER_SYNC_AFTER_RULE_CHANGE',2);
    await server.wait('$/cancelRequest',c,m=>m.params.id===liveRequest.id);
    await server.wait('textDocument/didClose',c,m=>m.params.textDocument.uri===liveUri);
    server.result(liveRequest.id,{items:[{insertText:'SHOULD_NOT_DISPLAY',command:cmd('privacy-late',ACCEPT)}]});
    await delay(180);
    assert(!JSON.stringify(server.log.slice(c)).includes('NEVER_SYNC_AFTER_RULE_CHANGE'));
    assert(!w.messages(ghost,h).some(m=>m.params.text==='SHOULD_NOT_DISPLAY'));
    noPredictions();
    // Deleting the rule restores a fresh editor snapshot, never stale text.
    checkpoint();writeFileSync(rules,'*.private.rs\n');
    live.text='let live = 2;';live.revision++;
    await editor(h,live);
    const reopened=await server.wait(open,c,m=>m.params.textDocument.uri===liveUri);
    assert.equal(reopened.params.textDocument.text,live.text);
    host('documentClosed',{document:516});focus(mainDoc);
    await server.wait('textDocument/didFocus',c,m=>m.params.textDocument?.uri===uri);
    ok('hard sensitive names, project ignore, nested Gitignore paths, live exclusion, cancellation and clean resync');
  } finally {
    rmSync(privacyRoot,{recursive:true,force:true});
  }

  checkpoint();
  host('settingsChanged',{settings:{...settings,nes:false}});
  typed('😀fn\r\nlet x = 2;\r\n',4);
  const onlyInline=await server.wait(inline,c);
  assert.equal(onlyInline.params.context.triggerKind,2);
  server.result(onlyInline.id,{items:[]});
  assert(!server.messages(unified,c).length && !server.messages(nes,c).length);
  checkpoint();
  host('settingsChanged',{settings:{...settings,inline:false}});
  typed('😀fn \r\nlet x = 2;\r\n',5);
  const onlyEdit=await server.wait(nes,c);
  assert(!server.messages(inline,c).length && !server.messages(unified,c).length);
  server.result(onlyEdit.id,{edits:[]});
  checkpoint();
  doc.selections=[{start:wp(1,1),end:wp(1,3)}];sel();
  await delay(160);
  doc.selections=[...cursor(1,2),...cursor(2,2)];sel();
  await delay(150);noPredictions();
  doc.selections=cursor(1,5);sel();
  host('settingsChanged',{settings:{...settings,languageDeny:'RUST'}});
  await server.wait('textDocument/didClose',c);
  typed('😀fn x\r\nlet x = 2;\r\n',6);
  await delay(180);noPredictions();
  checkpoint();host('settingsChanged',{settings});await editor();
  assert.equal((await server.wait(open,c)).params.textDocument.version,doc.revision);
  ok('independent provider switches, disallowed selections, live filter changes and fresh resync');

  checkpoint();
  doc.revision++;doc.text='😀fn x\r\nlet x = 5;\r\n';
  host('documentChanged',{document:1,revision:doc.revision,baseRevision:0,changes:[]});
  await editor();
  assert.equal((await server.wait(open,c)).params.textDocument.text,doc.text);
  assert.equal(server.messages(change,c).length,0);
  host('foldersChanged',{folders:[]});
  const folders=await server.wait('workspace/didChangeWorkspaceFolders',c);
  assert.equal(folders.params.event.removed[0].uri,pathToFileURL(other).href);
  ok('lost baseRevision recovery and workspace folder changes');

  // The caret is three lines above the symbol, as in a VS Code NES preview.
  // The mock deliberately returns the entire line, including unchanged context.
  const example=file(7,'main.cpp','cpp',[
    ...Array(116).fill(''),'    cerr << "rank = ";','','','    cout<<asdsf;','}'
  ].join('\r\n'));
  example.selections=cursor(117,18);
  host('documentOpened',example);focus(example);
  const viewport=(start,end)=>host('selectionChanged',{document:7,revision:0,selections:example.selections,visibleLines:{start,end}});
  viewport(96,122);
  const cpp=await sendEdit('cpp','    cout<<make_tmp;',at(119,0,119,16));
  assert.deepEqual(cpp.params,editParams(wp(120,11),wp(120,16),'make_tmp'));
  assert.equal(w.messages('winc/openFile',h).length,0);
  assert.equal(w.messages(pick,h).length,0);
  checkpoint();
  viewport(98,120);
  await delay(80);
  assert.equal(w.messages(native,h).length,0);
  noPredictions();
  const cppAcceptance=replay(cpp,{expected:example.text.replace('asdsf','make_tmp'),away:true});
  w.send(cppAcceptance);
  await feedback('cpp',EDIT);
  host('documentClosed',{document:7});focus(mainDoc);
  ok('C++ preview at 120 with caret at 117, no borrowed line or focus change, minimal replacement');

  doc.selections=cursor(1,2);sel();
  const nInline=await sendEdit('n-inline','abc\n↪',at(0,2));
  assert.deepEqual(nInline.params,editParams(wp(1,2),wp(1,2),'abc\n↪'));
  await finishEdit('n-inline',nInline);
  const prefix=await manual('complete');
  h=w.log.length;
  server.result(prefix.id,{items:[{insertText:'abc',range:at(0,2),command:cmd('prefix',ACCEPT)}]});
  await editor();
  await w.wait(ghost,h,v=>v.params.text==='abc');
  checkpoint();typed('😀afn x\r\nlet x = 5;\r\n',3,true);
  await w.wait(ghost,h,m=>m.params.revision===doc.revision && m.params.text==='');
  const advanced=await server.wait(unified,c);
  server.error(advanced.id,-32802,'Server cancelled');
  ok('native NES insertion and Escape, prefix typing clears rebased completion, server cancellation');

  doc.vim={mode:'normal',pending:''};
  host('modeChanged',{document:1,vim:doc.vim});
  const normal=await sendEdit('normal','value',at(1,4,1,5));
  await finishEdit('normal',normal);
  checkpoint();
  action('complete');await editor();
  await w.wait('winc/notify',h,m=>m.params.message.includes('插入模式'));
  noPredictions();
  const awaiting=await sendEdit('pending','value',at(1,4,1,5));
  checkpoint();
  host('modeChanged',{document:1,vim:{mode:'normal',pending:'g'}});
  const pendingClear=await w.wait(native,h,m=>m.params.range===null);
  replay(awaiting,{clear:pendingClear});
  await feedback('pending',IGNORE);
  delete doc.vim;
  host('modeChanged',{document:1,vim:null});
  ok('idle Vim normal mode allows native edits, no ghosts, pending commands clear the edit');

  checkpoint();
  const target=file(6,'other.rs','rust','let n = 5;');
  target.selections=cursor(1,5);
  const targetUri=pathToFileURL(target.path).href;
  host('documentOpened',target);
  await server.wait(open,c,m=>m.params.textDocument.uri===targetUri);
  const otherKey={uri:targetUri,version:0};
  // A target can disappear while getEditor is verifying the *source*.
  const checking=await manual();
  h=w.log.length;
  server.result(checking.id,editResult('lost-target','other',at(0,4,0,5),otherKey));
  const verify=await w.wait('winc/getEditor',h);
  host('documentClosed',{document:6});
  await feedback('lost-target',IGNORE);
  await w.wait('$/cancelRequest',h,v=>v.params.id===verify.id);
  host('documentOpened',target);
  w.result(verify.id,doc);
  await server.wait(open,c,m=>m.params.textDocument.uri===targetUri);
  assert(!w.messages('winc/setStatus',h).some(m=>m.params.text?.includes('other.rs')));
  checkpoint();
  typed('😀fn x\r\nlet x = 5;\r\n',6);
  const jumpRequest=await server.wait(unified,c);
  const jumpItem={text:'renamed',range:at(0,4,0,5),command:cmd('cross')};
  server.result(jumpRequest.id,{suggestion:{kind:'jump',presentation:'jump',target:otherKey,items:[jumpItem]}});
  await editor();
  const link=await w.wait('winc/setStatus',h,v=>v.params.text?.includes('other.rs'));
  assert(!w.messages(native,h).length && !w.messages('winc/openFile',h).length);
  assert.equal(server.messages('textDocument/didShowInlineEdit',c).length,0);
  checkpoint();
  host('editSuggestionAccepted',{document:6,position:wp(1,5)});
  host('statusClicked',{id:link.params.id});
  host('statusClicked',{id:link.params.id});
  const jump=await w.wait('winc/openFile',h);
  assert.deepEqual(jump.params,{path:target.path,view:'text',line:1,column:5});
  assert.equal(server.messages(exe,c).length,0);
  focus(target);
  await editor();
  const cross=await showEdit('cross','renamed');
  assert.deepEqual(cross.params,editParams(wp(1,5),wp(1,6),'renamed'));
  assert.equal(w.messages('winc/openFile',h).length,1);
  await finishEdit('cross',cross,'let renamed = 5;');
  host('documentClosed',{document:6});focus(mainDoc);
  const stale=await manual();
  server.result(stale.id,editResult('closed','no',at(0,4,0,5),otherKey));
  await feedback('closed',IGNORE);
  host('statusClicked',{id:link.params.id});
  await delay(60);
  assert(!w.messages('winc/openFile',h).length && !w.messages(native,h).length);
  ok('unified jump requires a user click, then a fresh active target, no implicit write or closed-file access');

  const wrongVersion=await manual();
  server.result(wrongVersion.id,editResult('wrong-version','x',at(0,2),{...key(),version:doc.revision-1}));
  await feedback('wrong-version',IGNORE);
  assert.equal(w.messages(native,h).length,0);
  for (const [id,text] of [['bytes','🎮'.repeat(4097)],['lines','\r\n'.repeat(64)]]) {
    const tooLarge=await manual();
    server.result(tooLarge.id,editResult(id,text,at(0,2)));
    await feedback(id,IGNORE);
    assert(!w.messages(native,h).length && !server.messages('textDocument/didShowInlineEdit',c).length);
  }
  ok('wrong version, oversized UTF-8 and over 64 lines discarded before display');

  checkpoint();
  server.notify('didChangeStatus',{kind:'Inactive',message:'Content exclusion'});
  await w.wait('winc/setStatus',h,m=>m.params.text?.includes('不可用'));
  typed('😀fn xxx\r\nlet x = 5;\r\n',8);
  await delay(170);noPredictions();
  server.notify('didChangeStatus',{kind:'Normal',message:'Ready'});
  await w.wait('winc/setStatus',h,m=>m.params.text?.includes('就绪'));
  const far=file(8,'far.rs','rust','fn x() {\n'+'\n'.repeat(20)+'    old();\n}');
  host('documentOpened',far);focus(far);
  const offscreen=await sendEdit('offscreen','new',at(21,4,21,7));
  assert.deepEqual(offscreen.params,editParams(wp(22,5),wp(22,8),'new'));
  assert.equal(w.messages('winc/openFile',h).length,0);
  const afterReveal=replay(offscreen,{expected:far.text.replace('old','new'),away:true});
  checkpoint();
  far.selections=cursor(22,5);
  host('selectionChanged',{document:8,revision:0,selections:far.selections,visibleLines:{start:16,end:23}});
  await delay(560);
  noPredictions();
  assert(!server.messages(exe,c).length);
  assert(!w.messages(native,h).length && !server.messages('textDocument/didShowInlineEdit',c).length);
  w.send(afterReveal);
  await feedback('offscreen',EDIT);
  host('documentClosed',{document:8});focus(mainDoc);
  await server.wait('textDocument/didFocus',c,m=>m.params.textDocument?.uri===uri);
  ok('inactive status suppresses requests, first Tab preserves offscreen edit and second Tab accepts');
  if(process.argv[3]) ok('Winc dev decoder, Tab, Escape, clear, one-step undo and redo on actual notifications');

  checkpoint();
  const tabs=Array.from({length:27},(_,i)=>file(100+i,'tab'+i+'.rs','rust','fn f(){}'));
  for(const tab of tabs)host('documentOpened',tab);
  const recent=tabs.at(-1);
  focus(recent);
  await editor();
  const lastTab=pathToFileURL(recent.path).href;
  await server.wait('textDocument/didFocus',c,m=>m.params.textDocument?.uri===lastTab);
  assert.equal(server.messages(open,c).length,24);
  assert.equal(server.messages('textDocument/didClose',c).length,1);
  checkpoint();focus(mainDoc);await editor();
  await server.wait(open,c,m=>m.params.textDocument.uri===uri && m.params.textDocument.version===doc.revision);
  for(const tab of tabs)host('documentClosed',{document:tab.document});
  noPredictions();
  ok('bounded 24-document working set, reactivation restores a fresh version');

  checkpoint();
  const rename=file(201,'rename.rs','rust','let data = 1;');
  host('documentOpened',rename);focus(rename);
  await server.wait(open,c,m=>m.params.textDocument.uri===pathToFileURL(rename.path).href);
  rename.path=join(root,'rename.key');
  focus(rename);
  typed('BLOCKED_AFTER_SAVE_AS',2);
  await server.wait('textDocument/didClose',c,m=>m.params.textDocument.uri.endsWith('rename.rs'));
  await delay(160);
  noPredictions();
  assert(!JSON.stringify(server.log.slice(c)).includes('BLOCKED_AFTER_SAVE_AS'));
  host('documentClosed',{document:201});focus(mainDoc);
  ok('Save As to denied suffix invalidates the original document before any new change can leak');

  checkpoint();
  server.send({id:800,method:'window/showMessageRequest',params:{type:2,message:'Usage quota exceeded',actions:[{title:'More information'}]}});
  const billing=await w.wait(pick,h);
  w.result(billing.id,{index:1});
  assert.deepEqual((await server.wait(800,c)).result,{title:'More information'});
  typed('😀fn xx\r\nlet x = 5;\r\n',7);
  await delay(200);noPredictions();
  server.send({id:801,method:'workspace/applyEdit',params:{}});
  assert.equal((await server.wait(801,c)).error.code,-32601);
  checkpoint();action('account');w.result((await w.wait(pick,h)).id,{index:2});
  const confirm=await w.wait(pick,h,m=>m.params.title.includes('退出'));
  w.result(confirm.id,{index:1});
  const out=await server.wait('signOut',c);
  server.result(out.id,null);
  await w.wait('winc/setStatus',h,m=>m.params.text?.includes('未登录'));
  typed('signed out',5);await delay(170);noPredictions();
  ok('quota backoff, message action, no remote write, sign out');
  for (const method of ['winc/setDecorations','winc/applyEdit','winc/sendKeys']) {
    assert.equal(w.messages(method).length,0,method+' must not be used');
  }
  await close();
  assert.equal(server.messages('shutdown').length,1);
  assert.equal(server.messages('exit').length,1);
  assert.equal(server.messages('signIn').length,1);
  ok('shutdown and exit, no idle retries');
  const {recovery}=await import('./recovery.mjs');
  await recovery({listener,pipe,settings,doc:mainDoc});
} catch (err) {
  console.error('last host methods',w.log.slice(-12).map(m=>[m.method,m.params?.text,m.params?.message]));
  console.error('last CLS methods',server?.log.slice(-12).map(m=>[m.method,m.id]));
  throw err;
} finally {
  clearTimeout(timeout);
  if(child.exitCode===null)child.kill();
  socket?.destroy();
  listener.close();
}

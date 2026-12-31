import assert from 'node:assert/strict';
import { once } from 'node:events';
import { Wire, start, delay } from './rpc.mjs';

// Reconnect uses a new process generation. A dead transport must not keep
// responding with stale suggestions or restart itself during ordinary typing.
export async function recovery({listener,pipe,settings,doc}) {
  const {host,child,close}=start({...process.env,WINC_MOCK_PIPE:pipe});
  let socket;
  let connections=0;
  const count=()=>connections++;
  listener.on('connection',count);
  async function ready(connection) {
    [socket]=await connection;
    const server=new Wire(socket,socket);
    const init=await server.wait('initialize');
    server.result(init.id,{capabilities:{textDocumentSync:2}});
    await server.wait('initialized');
    server.notify('didChangeStatus',{kind:'Normal',message:'Ready'});
    const current=await server.wait('textDocument/didOpen');
    assert.equal(current.params.textDocument.text,doc.text);
    assert.equal(current.params.textDocument.version,doc.revision);
    server.on('msg',m=>{if(m.method==='shutdown')server.result(m.id,null);});
    return server;
  }
  const edit=()=>{
    doc.revision++;
    doc.text+=' ';
    host.notify('winc/documentChanged',doc);
    host.notify('winc/selectionChanged',doc);
  };
  try {
    const connected=once(listener,'connection');
    host.notify('winc/initialize',{version:'0.4.390',protocol:1,settings});
    host.notify('winc/documentOpened',doc);
    host.notify('winc/activeEditorChanged',doc);
    host.notify('winc/selectionChanged',doc);
    const first=await ready(connected);
    edit();
    await first.wait('textDocument/copilotSuggest');
    socket.destroy();
    await host.wait('winc/setStatus',0,m=>m.params.text.includes('未连接'));
    edit();await delay(200);
    assert.equal(connections,1);
    assert.equal(host.messages('winc/setGhostText').length,0);
    const secondConnection=once(listener,'connection');
    host.notify('winc/action',{action:'account'});
    const menu=await host.wait('winc/showPick');
    host.result(menu.id,{index:3});
    const second=await ready(secondConnection);
    assert.equal(connections,2);
    assert.equal(second.messages('textDocument/copilotSuggest').length,0);
    edit();
    const req=await second.wait('textDocument/copilotSuggest');
    second.error(req.id,-32000,'network unreachable');
    await host.wait('winc/setStatus',0,m=>m.params.text.includes('请求暂缓'));
    edit();await delay(210);
    assert.equal(second.messages('textDocument/copilotSuggest').length,1);
    await close();
    console.log('PASS unexpected CLS exit, manual reconnect, fresh resync, network backoff');
  } finally {
    listener.off('connection',count);
    socket?.destroy();
    if(child.exitCode===null)child.kill();
  }
}

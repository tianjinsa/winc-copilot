// Test client for the two independent Content-Length framed pipes.
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { spawn } from 'node:child_process';
import { resolve } from 'node:path';

export const binary = resolve(process.argv[2] ||
  ('target/debug/copilot-suggestions' + (process.platform === 'win32' ? '.exe' : '')));
export const delay = ms => new Promise(resolve => setTimeout(resolve, ms));

export const capabilities = {
  textDocumentSync: {openClose:true,change:2},
  inlineCompletionProvider: {},
  executeCommandProvider: {commands:[
    'github.copilot.finishDeviceFlow', 'github.copilot.didAcceptCompletionItem',
    'github.copilot.didAcceptNextEditSuggestionItem',
    'github.copilot.didRejectNextEditSuggestionItem',
    'github.copilot.didIgnoreNextEditSuggestionItem'
  ]}
};

export class Wire extends EventEmitter {
  log = [];
  buf = Buffer.alloc(0);
  constructor(input, output) {
    super();
    this.output = output;
    input.on('data', d => this.read(d));
  }
  read(data) {
    this.buf = Buffer.concat([this.buf, data]);
    for (;;) {
      const n = this.buf.indexOf('\r\n\r\n');
      if (n < 0) return;
      const len = Number(this.buf.subarray(0,n).toString().match(/Content-Length: (\d+)/i)[1]);
      if (this.buf.length < n + 4 + len) return;
      const value = JSON.parse(this.buf.subarray(n+4,n+4+len));
      this.buf = this.buf.subarray(n+4+len);
      assert.equal(value.jsonrpc, '2.0');
      this.log.push(value);
      this.emit('msg',value);
    }
  }
  send(obj, split = false) {
    const body = JSON.stringify({jsonrpc:'2.0',...obj});
    const frame = Buffer.from('Content-Length: '+Buffer.byteLength(body)+'\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n'+body);
    if (split) {
      for (let i=0;i<frame.length;i+=7) this.output.write(frame.subarray(i,i+7));
    } else this.output.write(frame);
  }
  notify(method,params) { this.send({method,params}); }
  result(id,result) { this.send({id,result}); }
  error(id,code,message) { this.send({id,error:{code,message}}); }
  messages(method,from=0) { return this.log.slice(from).filter(v => v.method===method); }
  wait(method,from=0,where=()=>true,ms=4000) {
    const matches = v => (typeof method==='string' ? v.method===method : v.id===method && !v.method) && where(v);
    const existing = this.log.slice(from).find(matches);
    if (existing) return Promise.resolve(existing);
    return new Promise((resolve,reject) => {
      const receive = v => {
        if (matches(v)) { clearTimeout(timer);this.off('msg',receive);resolve(v); }
      };
      const timer = setTimeout(()=>{
        this.off('msg',receive);
        reject(Error("timeout waiting for "+method+" after "+from+"; seen "+
          this.log.slice(from).map(x=>x.method || ('reply '+x.id)).join(', ')));
      },ms);
      this.on('msg',receive);
    });
  }
}

export function start(env) {
  const child = spawn(binary, [], {stdio:['pipe','pipe','pipe'],windowsHide:true,env});
  const host = new Wire(child.stdout,child.stdin);
  let stderr = '';
  child.stderr.on('data',d=>stderr+=d);
  const exited = new Promise(resolve=>child.once('exit',(code,signal)=>resolve({code,signal})));
  async function close() {
    host.notify('winc/exit',{});
    const timer=setTimeout(()=>child.kill(),3000);
    const {code}=await exited;
    clearTimeout(timer);
    assert.equal(code,0,stderr);
    assert.equal(stderr,'');
  }
  return {child,host,close};
}

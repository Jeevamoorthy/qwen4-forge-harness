import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
const profile = mkdtempSync(join(tmpdir(), 'forge-pane-test-'));
const server = createServer((req,res) => {
  res.setHeader('Content-Type','text/html');
  if (req.url === '/loading') {
    res.end('<div aria-busy="true">Loading</div><script>setTimeout(()=>document.body.innerHTML="Results ready",1200)</script>');
  } else res.end('<input id="name"><button style="margin-left:20px" onclick="document.querySelector(\'#result\').textContent=document.querySelector(\'#name\').value">Submit</button><p id="result"></p><div style="height:2000px">Bottom</div>');
});
await new Promise(r => server.listen(0,'127.0.0.1',r));
const bridge = spawn(process.execPath,['desktop/browser/pane.mjs',profile,'--serve'],{stdio:['pipe','pipe','inherit'],windowsHide:true});
const lines = createInterface({input:bridge.stdout})[Symbol.asyncIterator]();
async function action(data) {
  bridge.stdin.write(JSON.stringify(data)+'\n');
  const line = await lines.next();
  if (line.done) throw Error('Browser bridge stopped');
  const response = JSON.parse(line.value);
  if (!response.ok) throw Error(response.error);
  return response.result;
}
try {
  await action({action:'open',url:'http://127.0.0.1:'+server.address().port});
  const resized=await action({action:'resize',width:520,height:850});
  assert.deepEqual(resized.viewport,{width:520,height:850});
  await action({action:'point',x:45,y:18});
  await action({action:'type',text:'Interaction verified'});
  await action({action:'point',x:230,y:18});
  const read=await action({action:'read'});
  assert.match(read.text,/Interaction verified/);
  const scrolled=await action({action:'scroll',x:400,y:500,delta:600});
  assert.ok(scrolled.viewport);
  assert.ok((await action({action:'read'})).scrollY > 0);
  const loadingUrl = 'http://127.0.0.1:'+server.address().port+'/loading';
  assert.equal((await action({action:'open',url:loadingUrl,reuse:true})).status,'loading');
  await new Promise(r=>setTimeout(r,1400));
  assert.equal((await action({action:'read'})).status,'ready');
  console.log('Pane resize, click, typing and scrolling passed.');
} finally {
  await action({action:'close'}).catch(()=>{});
  bridge.stdin.end();
  await new Promise(r=>server.close(r));
  await new Promise(r=>setTimeout(r, 1000));
  try { rmSync(profile,{recursive:true,force:true,maxRetries:2,retryDelay:300}); }
  catch { console.warn('Temporary browser profile remains at ' + profile); }
}

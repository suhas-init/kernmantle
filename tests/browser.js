// Run with node tests/browser.js. Exercise the production extension's transaction
// boundaries without touching personal windows or making a network request.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const hook = () => ({addListener(fn) { this.fire = fn; }});
const replies = [], opened = [], removed = [];
const channel = {
  onDisconnect: hook(), onMessage: hook(),
  postMessage(msg) { replies.push(msg.state); }
};
let windows = [{id:1}], tabs = [
  {id:1, index:0, windowId:1, active:true},
  {id:2, index:1, windowId:1, active:false}
];
const browser = {
  runtime: {connectNative: () => channel},
  windows: {onCreated:hook(), onRemoved:hook(), getAll:async () => windows},
  browserAction: {setBadgeText() {}},
  tabs: {
    onActivated:hook(), onRemoved:hook(), onUpdated:hook(), onMoved:hook(),
    query:async () => tabs.map(t => ({...t})),
    remove:async id => removed.push(id),
    async create({url}) {
      opened.push(url);
      tabs.forEach(t => t.active = false);
      const fresh = {id:3, index:2, windowId:1, active:true};
      tabs.push(fresh);
      return fresh;
    }
  }
};
const context = vm.createContext({browser, URL, clearTimeout, setTimeout});
vm.runInContext(fs.readFileSync("browser/firefox/background.js","utf8"),context);
let id = 0;
const prepare = (op,arg = null) => channel.onMessage.fire({id:++id,prepare:{op,arg}});
const commit = () => channel.onMessage.fire({id,commit:true});

async function check() {
  windows.push({id:2});
  await prepare("new");
  assert.equal(replies.pop(),"ambiguous");
  windows.pop();
  windows[0].incognito = true;
  await prepare("new");
  assert.equal(replies.pop(),"ambiguous");
  windows[0].incognito = false;
  for (const url of ["javascript:alert(1)","https://user@example.org","https://127.0.0.1/"]) {
    await prepare("visit",url);
    assert.equal(replies.pop(),"failed");
  }
  for (const [op,arg] of [["select",0],["select",21],["numbers","url"],
                         ["follow","javascript:code"],["locate","a".repeat(121)]]) {
    assert.throws(() => context.validate({op,arg}), /invalid/);
  }
  let deliveries = 0;
  browser.tabs.executeScript = async (id, options) => {
    assert.equal(options.file, "semantic.js");
    assert.equal(options.frameId, 0);
    return ["first-document"];
  };
  browser.tabs.sendMessage = async (id, msg) => {
    if (msg.dismiss) return;
    deliveries++;
    assert.equal(msg.document, "first-document");
    return undefined; // A different document must not answer.
  };
  await prepare("select",1);
  await commit();
  assert.equal(replies.pop(),"failed");
  await prepare("numbers");
  browser.tabs.onActivated.fire();
  await commit();
  assert.equal(replies.pop(),"changed");
  assert.equal(deliveries,1);
  const excerpt = () => channel.onMessage.fire({id:++id,prepare:{op:"selection",arg:null,transfer:"begin"}});
  browser.windows.get = async () => ({focused:true});
  browser.tabs.sendMessage = async () => { throw new Error("stale request must not read"); };
  await channel.onMessage.fire({id:++id,prepare:{op:"selection",arg:null,transfer:"verify",source:"old"}});
  await commit();
  assert.equal(replies.pop(),"changed");
  browser.tabs.sendMessage = async () => ({detail:"Selection unavailable."});
  await excerpt();
  await commit();
  assert.equal(replies.pop(),"changed"); // Old feedback-only response.
  browser.tabs.sendMessage = async () => ({eligible:true,detail:"computer open terminal"});
  await excerpt();
  browser.tabs.onUpdated.fire(1,{url:"https://example.com/"});
  await commit();
  assert.equal(replies.pop(),"changed");
  await excerpt();
  await channel.onMessage.fire({id,abort:true});
  replies.length=0;
  await commit();
  assert.equal(replies.length,0);
  await excerpt();
  await commit();
  assert.equal(replies.pop(),"done");
  assert.deepEqual(opened,[]);
  assert.deepEqual(removed,[]);
  await prepare("new");
  tabs.forEach(t => t.active = !t.active);
  await commit();
  assert.equal(replies.pop(),"changed");
  await prepare("close");
  assert.match(context.review().text,/number 2/);
  context.answer(id,true);
  browser.tabs.onUpdated.fire(2,{status:"loading"});
  await commit();
  assert.equal(replies.pop(),"changed");
  await prepare("close");
  await commit();
  assert.equal(replies.pop(),"denied");
  assert.deepEqual(removed,[]);

  const query = "rust programming tutorials";
  await prepare("search",query);
  assert.ok(context.review().text.endsWith(query));
  context.answer(id,false);
  await commit();
  assert.equal(replies.pop(),"denied");
  await prepare("search",query);
  context.answer(id,true);
  await channel.onMessage.fire({id,abort:true});
  await commit();
  assert.deepEqual(opened,[]);
  await prepare("search",query);
  context.answer(id,true);
  assert.deepEqual(opened,[]);
  await commit();
  await commit(); // cannot replay
  assert.deepEqual(opened,["https://duckduckgo.com/?q=rust%20programming%20tutorials"]);
  assert.equal(replies.pop(),"done");
}
check().then(() => console.log("Browser guards passed"));

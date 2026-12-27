// The disposable panel sees a local project with synthetic tickets only.
export { checking, theme } from 'herdr';
export const home = () => '/qa';
export const props = () => ({pane:1});
export const focused = () => ({pane:1,tab:1});
export const panes = () => [{pane:1,tab:1,mod:'blockodile'}];
export const spaces = () => [{id:1,machine:null,folder:'/qa/example',tabs:[{id:1}]}];
export const window = () => ({visible:true});
export const settings = () => ({});
export const run = () => { throw Error('Read-only preview'); };
export const readTextFile = async () => { throw Error('No saved state'); };

const repo = 'example/demo';
const url = 'https://github.com/' + repo + '/pull/1';
const pr = {number:1,url,title:'Show completed tickets',state:'OPEN',isDraft:false,
  author:{login:'example'},isCrossRepository:false,headRefOid:'a'.repeat(40),
  baseRefOid:'b'.repeat(40),headRefName:'example',baseRefName:'main',changedFiles:0,
  comments:[],updatedAt:'2026-12-27T00:00:00Z'};
const board = Array.from({length:43},(_,i)=>({
  key:repo+'#'+(i+2),title:'Finished ticket '+(i+1),status:'Done',done:true,
}));
const items = [
  {id:'preview',kind:'ticket',key:repo+'#1',title:pr.title,status:'done',prs:[url],
    checkedHead:pr.headRefOid,screenQA:{[url]:{head:pr.headRefOid,state:'running'}}},
  {id:'finished',kind:'ticket',key:board[42].key,title:board[42].title,status:'done'},
];

export async function exec(cmd,args) {
  const ok = data => ({code:0,stdout:typeof data==='string'?data:JSON.stringify(data)});
  if (cmd==='/usr/bin/git') return ok(args.includes('rev-parse')?'/qa/example':'https://github.com/'+repo);
  if (cmd==='gh' && args[1]==='list') return ok(args.includes('closed')?[]:[pr]);
  if (cmd==='gh' && args[1]==='view') return ok(pr);
  if (args[0]==='herdr' && args[1]==='queue') return ok({repos:repo,items,mine:[],paused:false});
  if (args[0]==='herdr' && args[1]==='board') return ok(board);
  if (args[2]==='checks') return ok([{name:'On-screen QA',state:'waiting',why:'QA is running'}]);
  return {code:1,stdout:'',stderr:'Unavailable in isolated preview'};
}

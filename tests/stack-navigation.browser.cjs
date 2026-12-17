// Production review UI with the local stack IPC boundary mocked.
const {chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright');
const assert=require('node:assert/strict');
(async()=>{
  const path=require('node:path');
  let browser;
  try{
    const url='http://dispatch.test/';
    browser=await chromium.launch({channel:'chrome',executablePath:process.env.CHROMIUM_PATH,headless:true});
    const page=await browser.newPage({viewport:{width:1200,height:900}});
    page.setDefaultTimeout(15000);
    const errors=[];page.on('pageerror',error=>errors.push(error.message));
    await page.addInitScript(()=>{
      const branches=['main','DEMO-1','DEMO-2','DEMO-3','DEMO-4','DEMO-5'];
      const reviews=branches.slice(1).map((id,i)=>({id,title:id,version:1,source:{repo:'/example',headRef:`user/${id}`,baseRef:branches[i],base:String(i).repeat(40),head:String(i+1).repeat(40)},files:[{path:'example.txt',status:'M',before:'old',after:id,unavailable:null},{path:'migrations/meta/0114_snapshot.json',status:'A',before:'',after:'{}',unavailable:null}]}));
      const queue=reviews.slice();
      const members=()=>reviews.map((item,i)=>({reviewId:queue.includes(item)?item.id:null,number:null,source:item.source,commits:[{head:'abcde'[i].repeat(40),subject:`First ${item.id}`},{head:item.source.head,subject:`Last ${item.id}`}]}));
      window.captures=[];window.results={};window.sent=[];
      window.__TAURI_INTERNALS__={metadata:{currentWindow:{label:'main'},currentWebview:{label:'main'}},transformCallback:()=>1,invoke:async(command,args)=>{
        switch(command){
          case 'plugin:event|listen':return 1;
          case 'desktop_bootstrap':return {checkpoint:null,review:null};
          case 'desktop_ready':case 'desktop_checkpoint':case 'plugin:event|unlisten':return;
          case 'list_reviews':return queue.map((r,i)=>({...r,fileCount:r.files.length,complete:!!window.results[r.id],intakeAt:i+1}));
          case 'review_stacks':return Object.fromEntries(queue.map(r=>[r.id,{position:reviews.findIndex(m=>m.source.headRef===r.source.headRef),members:members()}]));
          case 'stack_view':{
            window.captures.push(args.base[0]+args.head[0]);
            return {source:{...reviews[0].source,headRef:args.branch,base:args.base,head:args.head},files:reviews[0].files};
          }
          case 'stack_comment':return {...args.comment,commit:args.head};
          case 'submit_review':window.sent.push(args);return window.results[args.id]={requestId:args.id,status:'complete',feedback:args.feedback};
          case 'open_review':return queue.find(r=>r.id===args.id);
          case 'review_context':return null;
          case 'review_result':return window.results[args.id]||null;
          case 'list_review_agents':case 'pr_dispositions':return [];
          case 'file_identities':return {};
          case 'review_freshness':return true;
          case 'change_details':return {commits:args.selection?1:2,attributed:true,workspaces:{DEMO:'example'},files:{'example.txt':{added:1,removed:1,generated:null,shared:0,contributors:[],byCommit:args.selection?{[args.selection.head]:2}:{['a'.repeat(40)]:1,['1'.repeat(40)]:1}}}};
          case 'github_source':return {items:[],heads:[],partial:false,polling:false};
          default:throw Error(`Unexpected command ${command}`);
        }
      }};
    });
    // Serve the built desktop bundle without binding a port or contacting a network.
    await page.route('**/*',route=>{
      const request=new URL(route.request().url());
      if(request.origin!==new URL(url).origin)return route.abort();
      const file=request.pathname==='/'?'index.html':request.pathname.slice(1);
      return route.fulfill({path:path.join(__dirname,'../dist',file)});
    });
    await page.goto(url);
    const nav=page.getByRole('region',{name:'Revision range'});
    const summary=page.getByRole('textbox',{name:'Final summary',exact:true});
    await nav.waitFor();
    assert.equal(await nav.locator('.range-branch').count(),5);
    assert.deepEqual(await page.locator('.stack-position').allTextContents(),['Stack 1/5','Stack 2/5','Stack 3/5','Stack 4/5','Stack 5/5']);
    const details=page.getByRole('button',{name:/Change details/});
    await details.click();
    await page.locator('.change-meta').getByText('Up to date').waitFor();
    assert.equal(await page.locator('.issue-list button').count(),1);
    await page.locator('.progress-labels button').first().click();
    assert.equal(await page.locator('.diff-layout').count(),0);
    await page.getByText('Files changed (0)').waitFor();
    await page.getByText('Show all ×').click();
    await page.getByText('Files changed (2)').waitFor();
    const generated=page.locator('.diff-layout[data-file-path$="snapshot.json"] .file-name');
    assert.equal(await generated.getAttribute('aria-expanded'),'false');
    await page.locator('.count-row').filter({hasText:'Generated'}).click();
    await page.getByText('Files changed (1)').waitFor();
    assert.equal(await generated.getAttribute('aria-expanded'),'true');
    assert.equal(await page.locator('.diff-layout').count(),1);
    await page.getByText('Show all ×').click();
    await details.click();
    await summary.fill('Unsubmitted notes');
    for(const id of ['DEMO-2','DEMO-5','DEMO-1']){
      await nav.locator('.range-branch').filter({hasText:id}).click();
      await nav.locator('.range-branch[aria-pressed=true]').filter({hasText:id}).waitFor();
      assert.equal(await summary.inputValue(),id==='DEMO-1'?'Unsubmitted notes':'');
    }
    await nav.getByText('Expand all').click();
    const commit=subject=>nav.locator('.range-commit').filter({hasText:subject});
    await commit('Last DEMO-2').click();
    await nav.getByText('1 commit selected').waitFor();
    await summary.fill('Commit draft');
    await commit('First DEMO-1').click({modifiers:['Shift']});
    await nav.getByText('4 commits selected').waitFor();
    assert.equal(await summary.isEditable(),false);
    await page.getByRole('combobox',{name:/Feedback for/}).selectOption('DEMO-2');
    await page.waitForFunction(()=>document.querySelector('#review-summary')?.value==='Commit draft');
    await commit('First DEMO-3').click({modifiers:['Shift']});
    await nav.getByText('2 commits selected').waitFor();
    await nav.locator('.range-branch').filter({hasText:'DEMO-4'}).click({modifiers:['Shift']});
    await nav.getByText('5 commits selected').waitFor();
    await nav.getByText('Entire stack').click();
    await nav.getByText('10 commits selected').waitFor();
    await commit('Last DEMO-2').click();
    await nav.getByText('1 commit selected').waitFor();
    assert.equal(await summary.inputValue(),'Commit draft');
    assert.deepEqual(await page.evaluate(()=>window.captures),['b2','02','bc','b4','05','b2']);
    assert.equal(await page.locator('.stack-position').count(),5);
    await commit('First DEMO-1').click();
    await commit('First DEMO-1').and(page.locator('[aria-pressed=true]')).waitFor();
    await page.locator('.cm-line').filter({hasText:'DEMO-1'}).first().click();
    await page.getByRole('textbox',{name:'Line comment'}).fill('Keep this historical note');
    await page.keyboard.press('Meta+s');
    await nav.getByText('1/10 commits reviewed',{exact:false}).waitFor();
    assert.deepEqual(await page.evaluate(()=>window.sent),[]);
    await commit('Last DEMO-1').and(page.locator('[aria-pressed=true]')).waitFor();
    await nav.locator('.range-branch').filter({hasText:'DEMO-1'}).click();
    await page.locator('.disclosure-preview').filter({hasText:'50% reviewed'}).waitFor();
    await commit('Last DEMO-1').click();
    await nav.getByText('1 commit selected').waitFor();
    await commit('First DEMO-2').click({modifiers:['Shift']});
    await nav.getByText('2 commits selected').waitFor();
    await page.keyboard.press('Control+s');
    await nav.getByText('3/10 commits reviewed',{exact:false}).waitFor();
    const sent=await page.evaluate(()=>window.sent);
    assert.deepEqual(sent.map(s=>s.id),['DEMO-1']);
    assert.equal(sent[0].feedback.summary,'Unsubmitted notes');
    assert.equal(sent[0].feedback.comments[0].body,'Keep this historical note');
    assert.equal(sent[0].feedback.comments[0].commit,'a'.repeat(40));
    assert.equal(sent[0].feedback.comments[0].display,undefined);
    assert.deepEqual(sent[0].feedback.threadStates,[]);
    await commit('Last DEMO-2').and(page.locator('[aria-pressed=true]')).waitFor();
    await page.keyboard.press('Control+s');
    await nav.getByText('4/10 commits reviewed',{exact:false}).waitFor();
    assert.deepEqual(await page.evaluate(()=>window.sent.map(s=>[s.id,s.feedback.summary])),[['DEMO-1','Unsubmitted notes'],['DEMO-2','Commit draft']]);
    assert.deepEqual(errors,[]);
    console.log('PASS: virtual selections, owner choice, historical comment, partial save and cross-request completion');
  }finally{await browser?.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});

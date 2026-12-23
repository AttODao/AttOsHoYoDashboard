// Compiled-Dioxus UI check only. Synthetic replies on implemented API paths are
// not evidence of backend authorization, upstream identity binding, or real UV.
// Run after dx build; requires Node + Playwright and its Chromium runtime.
// Default: reduced motion. Pass --normal-motion to exercise animated native dialogs.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {createAuditReportSession} from './layout-audit.mjs';
const require=createRequire(import.meta.url);
const {chromium}=require(process.env.ATTOS_TEST_PLAYWRIGHT_MODULE || 'playwright');
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../..');
const uiManifest=fs.readFileSync(path.join(root,'dashboard-ui/Cargo.toml'),'utf8');const uiLicense=uiManifest.match(/^license = "(.+)"$/m)[1];
// The web build's About shows the web version: the root (server) crate's [package] version.
const webVersion=fs.readFileSync(path.join(root,'Cargo.toml'),'utf8').split(/^\[package\]$/m)[1].match(/^version = "(.+)"$/m)[1];
const webCore=webVersion.split(/[-+]/)[0].split('.').map(Number);
// Up to 1.8.0 one vX.Y.Z tag released web and app together; later web releases are web-vX.Y.Z.
const webTag=webCore[0]*1e6+webCore[1]*1e3+webCore[2]>1008000?`web-v${webVersion}`:`v${webVersion}`;
// BUILD_DIR is the compiled public directory (containing index.html and assets/).
const publicDir=path.resolve(process.env.BUILD_DIR || path.join(root,'target/dx/attos-dashboard-ui/release/web/public'));
assert.ok(fs.existsSync(path.join(publicDir,'index.html')),'build the Dioxus release UI first');
const csp=fs.readFileSync(path.join(root,'src/dashboard/http/ui.rs'),'utf8').match(/const CSP: &str = "([^"]+)"/)[1];
const uid=n=>`00000000-0000-4000-8000-${String(n).padStart(12,'0')}`;
const appLoginChallenge='E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM';
const user={id:uid(1),username:'synthetic-admin',is_admin:true,active:true,must_change_password:true};
const other={...user,id:uid(9),username:'synthetic-other',is_admin:false,active:false,must_change_password:false};
let runPlan=['queued','running','success'];
let verified=false,cookieSaved=false,webhookConfigured=false,notificationSaves=[],statusMode=null,accountsGame=null,challengeMode=null,calendarMode=null,historyMode=null,runProgress=[],passkeyDeletes=0,passkeys=[],credentialId,failLogout=false,allowLogin,allowSettings,expirePasswordSession=false,sessionExpired=false;
const createdUsers=[];
const secondAdmin={...user,id:uid(14),username:'synthetic-second-admin',must_change_password:false};
let failCreate=false,adminDeletes=0,loginFailureStatus=0,failPatch=false,passkeyHold=null,passkeyFail=false,releasePasskeys=()=>{},adminPatchHold=null,releaseAdminPatch=()=>{};
const rewardPatches=[];
const settingsImports=[];
const settingsExport={format:'ahd-settings',version:1,exported_at:'2026-11-09T01:02:03Z',rewards:[{game_kind:'genshin',enabled:true,local_time:'06:00'}],game_accounts:[{game_kind:'genshin',game_uid:'600000005',visible:true}],notifications:{webhook_configured:true,webhook_format:'discord',language:'ja',events:{reward_failed:true},app_events:{reward_failed:true},resin_warn_hours:2,daily_reminder_time:'21:00',weekly_reminder_time:'15:00'}};
const settingsReport={changes:[{section:'rewards',game_kind:'genshin',setting:'local_time',from:'06:00',to:'07:30'},{section:'game_accounts',game_kind:'genshin',game_uid:'600000005',setting:'visible',from:true,to:false},{section:'notifications',setting:'events.reward_claimed',from:false,to:true},{section:'notifications',setting:'resin_warn_hours',from:2,to:6}],skipped:[{section:'game_accounts',game_kind:'starrail',game_uid:'900000001',reason:'uid_not_found'}],webhook:{in_file:true,configured:false}};
const avatarIcon='https://act-webstatic.hoyoverse.com/game_record/genshin/character_side_icon/synthetic.png';
const bannerIcon='https://upload-os-bbs.hoyolab.com/game_record/calendar/synthetic-five.png';
const itemIcon='https://act-upload.hoyolab.com/game_record/hkrpg/item_icon/synthetic.png';
const awardIcon='https://fastcdn.hoyoverse.com/static-resource-v2/synthetic-award.png';
const validGenerated=value=>typeof value==='string'&&/^[A-Za-z0-9_-]{24}$/.test(value);
const loginGate=new Promise(resolve=>{allowLogin=resolve;});
const settingsGate=new Promise(resolve=>{allowSettings=resolve;});
const counts=new Map();const failures=[];
const accounts=[{id:uid(3),visible:false,detected:true,game_uid:'600000003'},{id:uid(4),visible:true,detected:false,game_uid:'600000004'},{id:uid(5),visible:true,detected:true,game_uid:'600000005'}].map(a=>({...a,hoyolab_account_id:uid(2),game_kind:'genshin',region:'os_usa',last_detected_at:new Date().toISOString()}));
accounts.push(...[{id:uid(6),game_kind:'genshin',game_uid:'600000006'},{id:uid(7),game_kind:'starrail',game_uid:'700000007'},{id:uid(8),game_kind:'starrail',game_uid:'700000008'}].map(a=>({...accounts[2],...a})));
const rewardSettings=['genshin','starrail'].map((game_kind,i)=>({id:uid(20+i),game_kind,enabled:false,local_time:'06:00',auth_status:'ready',next_run_at:null,last_run:null,is_sign:!!i,total_sign_day:12+i,today_award:i?null:{name:'Primogem',count:20,icon:awardIcon},last_checked_at:new Date().toISOString(),error_code:null,error_at:null}));
const hoursAgo=h=>new Date(Date.now()-h*3600e3).toISOString();
// Redemption codes: stored state only (never HoYoLAB); the checks below change these.
const codeGift=code=>`https://genshin.hoyoverse.com/en/gift?code=${code}`;
let codeRedemption={available:true,redemption_credentials:true,action_required:null,action_at:null,remedy:null,running:false,pending:1,bulk:[{game_account_id:uid(6),game_kind:'genshin',game_uid:'600000006',region:'os_usa',mode:'notify',codes:2},{game_account_id:uid(8),game_kind:'starrail',game_uid:'700000008',region:'prod_official_usa',mode:'off',codes:1}]};
const codeCatalogue={enabled:true,last_success_at:hoursAgo(1),consecutive_failures:0,next_fetch_at:hoursAgo(-2),codes:[{id:uid(90),game_kind:'genshin',code:'GENSHINGIFT',rewards:'Primogem*60;Mora*10000',first_seen_at:hoursAgo(5)},{id:uid(91),game_kind:'starrail',code:'STARRAILGIFT',rewards:'',first_seen_at:hoursAgo(30)}]};
const codeSettings=[{game_account_id:uid(5),game_kind:'genshin',game_uid:'600000005',region:'os_usa',mode:'auto'},{game_account_id:uid(6),game_kind:'genshin',game_uid:'600000006',region:'os_usa',mode:'notify'},{game_account_id:uid(8),game_kind:'starrail',game_uid:'700000008',region:'prod_official_usa',mode:'off'}];
const codeHistory=[{game_account_id:uid(5),game_kind:'genshin',game_uid:'600000005',code_id:uid(90),code:'GENSHINGIFT',source:'catalogue',state:'redeemed',retcode:0,updated_at:hoursAgo(2),next_attempt_at:null,redeem_url:codeGift('GENSHINGIFT')},{game_account_id:uid(6),game_kind:'genshin',game_uid:'600000006',code_id:uid(90),code:'GENSHINGIFT',source:'catalogue',state:'available',updated_at:null,next_attempt_at:null,redeem_url:codeGift('GENSHINGIFT')},{game_account_id:uid(5),game_kind:'genshin',game_uid:'600000005',code_id:null,code:'TYPEDCODE1',source:'manual',state:'invalid',retcode:-2003,updated_at:hoursAgo(3),next_attempt_at:null,redeem_url:null},{game_account_id:uid(5),game_kind:'genshin',game_uid:'600000005',code_id:null,code:'RANKCODE22',source:'manual',state:'rank_too_low',updated_at:hoursAgo(4),next_attempt_at:hoursAgo(-20),redeem_url:null}];
let adminCodes={enabled:true,interval_minutes:180,source_host:'hoyo-codes.seria.moe',last_attempt_at:hoursAgo(1),last_success_at:null,consecutive_failures:2,last_error:'timeout',next_fetch_at:hoursAgo(-2),catalogue:{genshin:{listed:1},starrail:{listed:1}},redemption:{auto_users:1,auto_uids:1,action_required_users:0,unknown:0}};
const codePatches=[],codeEntries=[],codeListed=[],adminCodeSaves=[];let codeRuns=0;
// HoYoverse login mock (the shapes of `docs/dashboard-api.json` HoyoverseLogin*): each request that reaches
// HoYoverse takes the next answer from `hoyoverseScript` ('captcha3', 'captcha4', 'email', 'linked', or a
// HoyoverseLoginError code). The password is checked to be sent and never recorded.
let hoyoverseScript=[],hoyoverseAttempt=null,hoyoverseRenewal={renewal_credentials:false,renewal_rejected:false};const hoyoverseRequests=[],stokenPastes=[];
const hoyoverseNone={state:'none',expires_at:null,email_hint:null,captcha:null,captcha_for:null,resend_available_at:null,code_attempts_left:null};
const hoyoverseCaptcha=version=>version===4?{version:4,session_id:'synthetic-session-4',gt:null,challenge:null,new_captcha:true,captcha_id:'synthetic-captcha-id',risk_type:'slide',user_info:'{"session_id":"synthetic-session-4"}',api_server:'gcaptcha4.captchami.com'}:{version:3,session_id:'synthetic-session-3',gt:'synthetic-gt',challenge:'synthetic-challenge',new_captcha:true,captcha_id:null,risk_type:null,user_info:null,api_server:'api-na.geetest.com'};
const hoyoverseErrors={wrong_credentials:422,captcha_failed:422,code_wrong:422,rate_limited:429,account_mismatch:409,upstream_unreachable:502,upstream_unknown:502,login_not_started:404,wrong_step:409,login_busy:409,invalid_input:400};
function hoyoverseAnswer(res,fallback,captchaFor='login'){
 const next=hoyoverseScript.shift()||fallback;const base={...hoyoverseNone,expires_at:hoursAgo(-1/6),email_hint:'s***@example.test'};
 if(next==='captcha3'||next==='captcha4'){hoyoverseAttempt={...base,state:'captcha_required',captcha:hoyoverseCaptcha(next==='captcha4'?4:3),captcha_for:captchaFor};return json(res,hoyoverseAttempt);}
 if(next==='email'){hoyoverseAttempt={...base,state:'email_code_required',resend_available_at:hoursAgo(-1/60),code_attempts_left:5};return json(res,hoyoverseAttempt);}
 if(next==='linked'){const newly=!verified;hoyoverseAttempt=null;verified=true;cookieSaved=true;hoyoverseRenewal={renewal_credentials:true,renewal_rejected:false,renewed_at:null};return json(res,{state:'linked',hoyolab_uid:'123',newly_linked:newly,redemption_started:false});}
 const kept=['captcha_failed','code_wrong','rate_limited','upstream_unreachable','wrong_step','login_busy'].includes(next)&&hoyoverseAttempt;
 if(next==='captcha_failed'&&kept)hoyoverseAttempt={...hoyoverseAttempt,captcha:null};
 if(next==='code_wrong'&&kept)hoyoverseAttempt={...hoyoverseAttempt,code_attempts_left:Math.max(0,hoyoverseAttempt.code_attempts_left-1)};
 if(!kept)hoyoverseAttempt=null;
 const error={error:next,message:'synthetic static diagnostic',attempt:kept?hoyoverseAttempt:null};
 if(next==='rate_limited')error.retry_at=hoyoverseAttempt?null:hoursAgo(-0.1);
 if(next==='account_mismatch'){error.hoyolab_uid='123';error.login_uid='456';}
 return json(res,error,hoyoverseErrors[next]||502);
}
// Backend error codes (gateway::error_code) must never be rendered raw in settings.
let sessions=[{id:uid(50),created_at:hoursAgo(2),last_seen_at:hoursAgo(0.1),expires_at:hoursAgo(-100),user_agent:'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/130.0 Safari/537.36',current:true},{id:uid(51),created_at:hoursAgo(30),last_seen_at:null,expires_at:hoursAgo(-70),user_agent:'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Safari/604.1',current:false},{id:uid(52),created_at:hoursAgo(50),last_seen_at:null,expires_at:hoursAgo(-50),user_agent:null,current:false}];
let apiTokens=[],passkeyOptionsBody;
const rewardRuns=[{id:uid(40),setting_id:uid(20),game_kind:'genshin',trigger:'scheduled',state:'failed',created_at:hoursAgo(20),ended_at:hoursAgo(19.9),attempt_count:1,attempts:[{number:1,outcome:'failed',error_code:'http:503',started_at:hoursAgo(20),finished_at:hoursAgo(19.9)}]}];
const json=(res,data,status=200)=>{res.writeHead(status,{'Content-Type':'application/json','Cache-Control':'no-store'});res.end(JSON.stringify(data));};
let origin;
const server=http.createServer(async(req,res)=>{
 try{
  const url=new URL(req.url,origin);const p=url.pathname;
  res.setHeader('X-Content-Type-Options','nosniff');res.setHeader('Cache-Control','no-store');
  if(p.startsWith('/api/v1/')){
   counts.set(p,(counts.get(p)||0)+1);
   let raw='';for await(const chunk of req){raw+=chunk;if(raw.length>16384)throw new Error('fixture request body too large');}
   const body=raw?JSON.parse(raw):null;
   if(req.method!=='GET')assert.equal(req.headers.origin,origin,'browser emits the real same-origin Origin');
   const actor=req.headers.cookie?.includes('attos_session=synthetic-a')?user:req.headers.cookie?.includes('attos_session=synthetic-b')?other:null;
   if(p==='/api/v1/auth/login'){
    if(loginFailureStatus)return json(res,{error:loginFailureStatus===403?'forbidden':'unavailable'},loginFailureStatus);
    const loginUser=body.username===user.username?user:body.username===other.username?other:null;
    if(!loginUser||body.password!=='synthetic-password-123')return json(res,{error:'unauthorized'},401);
    await loginGate;sessionExpired=false;res.setHeader('Set-Cookie',`attos_session=synthetic-${loginUser===user?'a':'b'}; HttpOnly; SameSite=Strict; Path=/`);return json(res,loginUser);
   }
   if(p==='/api/v1/auth/logout'){if(failLogout)return json(res,{error:'unavailable'},503);res.setHeader('Set-Cookie','attos_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0');return json(res,{});}
   if(p==='/api/v1/auth/passkey/options'){
    assert.equal(req.method,'POST');assert.ok(credentialId);passkeyOptionsBody=body;
    const publicKey={challenge:Buffer.from('synthetic-assertion-challenge-32-bytes').toString('base64url'),rpId:'localhost',userVerification:'required',timeout:60000};
    if(Object.hasOwn(body,'username')){assert.deepEqual(Object.keys(body),['username']);assert.equal(body.username,user.username);publicKey.allowCredentials=[{type:'public-key',id:credentialId,transports:['internal']}];}
    else assert.equal(Object.keys(body).length,0);
    return json(res,{challenge_id:uid(13),options:{publicKey}});
   }
   if(p==='/api/v1/auth/passkey/verify'){
    assert.equal(body.response.type,'public-key');assert.equal(body.response.id,credentialId);assert.equal(body.response.rawId,credentialId);
    assert.ok(body.response.response.clientDataJSON);assert.ok(body.response.response.authenticatorData);assert.ok(body.response.response.signature);
    assert.ok(body.response.response.userHandle===null||typeof body.response.response.userHandle==='string');
    res.setHeader('Set-Cookie','attos_session=synthetic-a; HttpOnly; SameSite=Strict; Path=/');return json(res,user);
   }
   if(p==='/api/v1/me/app-login'){
    assert.equal(req.method,'POST');
    if(!actor||sessionExpired)return json(res,{error:'unauthorized'},401);
    assert.deepEqual(Object.keys(body),['code_challenge']);assert.equal(body.code_challenge,appLoginChallenge);
    return json(res,{code:'0123456789abcdef'.repeat(4)});
   }
   if(!actor||sessionExpired)return json(res,{error:'unauthorized'},401);
   if(p==='/api/v1/me'&&req.method==='DELETE'){assert.deepEqual(body,{current_password:'wrong-synthetic-password',confirmation:user.username});return json(res,{error:'unauthorized'},401);}
   if(p==='/api/v1/me')return json(res,{...actor,onboarding:{password_change_required:actor.must_change_password,cookie_setup_complete:verified,cookie_status:verified?'verified':cookieSaved?'pending_verification':'not_configured',verification_available:true},capabilities:{reward_posting_available:true}});
   if(p==='/api/v1/me/hoyolab'){await settingsGate;return json(res,{id:cookieSaved||verified?uid(2):null,hoyolab_uid:verified?'123':null,status:verified?'verified':cookieSaved?'pending_verification':'not_configured',setup_complete:verified,updated_at:cookieSaved||verified?hoursAgo(1):null,verification_available:true,redemption_credentials:codeRedemption.redemption_credentials,renewal_credentials:hoyoverseRenewal.renewal_credentials,renewal_rejected:hoyoverseRenewal.renewal_rejected,renewed_at:hoyoverseRenewal.renewed_at||null,renewal_rejected_at:hoyoverseRenewal.renewal_rejected_at||null,remedy:hoyoverseRenewal.renewal_rejected?'hoyoverse_login':null});}
   if(p==='/api/v1/me/password'){
    assert.equal(req.method,'PUT');
    if(expirePasswordSession){sessionExpired=true;return json(res,{error:'unauthorized'},401);}
    // Never use value-printing assertions for request secrets.
    assert.ok(body.new_password==='synthetic-permanent-password-123');
    if(actor.must_change_password)assert.ok(!Object.hasOwn(body,'current_password'),'mandatory change omits current password');
    else {
     if(body.current_password==='wrong-synthetic-password')return json(res,{error:'unauthorized'},401);
     assert.ok(body.current_password==='synthetic-password-123');
    }
    actor.must_change_password=false;res.writeHead(204);return res.end();
   }
   // Intentionally empty/malformed success bodies exercise client-only acknowledgement policy, not the backend JSON contract.
   if(p==='/api/v1/me/hoyolab/cookie'){assert.equal(actor.must_change_password,false);assert.ok(body.cookie.startsWith('ltuid_v2=123;'));cookieSaved=true;res.writeHead(202,{'Content-Type':'application/json'});return res.end('ignored acknowledgement');}
   if(p==='/api/v1/me/hoyolab/sync'){assert.equal(req.method,'POST');assert.deepEqual(body,{});assert.ok(verified);res.writeHead(204);return res.end();}
   if(p==='/api/v1/me/hoyolab/login'&&req.method==='GET')return json(res,hoyoverseAttempt||hoyoverseNone);
   if(p==='/api/v1/me/hoyolab/login'&&req.method==='DELETE'){hoyoverseAttempt=null;res.writeHead(204);return res.end();}
   if(p==='/api/v1/me/hoyolab/login'){assert.equal(req.method,'POST');assert.deepEqual(Object.keys(body).sort(),['account','password']);assert.ok(body.account&&typeof body.password==='string'&&body.password.length>0);hoyoverseRequests.push({path:p,account:body.account});return hoyoverseAnswer(res,'captcha3');}
   if(p.startsWith('/api/v1/me/hoyolab/login/')){
    assert.equal(req.method,'POST');hoyoverseRequests.push({path:p,body:p.endsWith('/code')?{code:body.code}:body});
    if(!hoyoverseAttempt)return json(res,{error:'login_not_started',message:'synthetic static diagnostic',attempt:null},404);
    if(p==='/api/v1/me/hoyolab/login/captcha'){assert.equal(hoyoverseAttempt.state,'captcha_required');assert.ok(hoyoverseAttempt.captcha,'a result needs a loaded CAPTCHA');assert.equal(body.version,hoyoverseAttempt.captcha.version);assert.equal(body.session_id,hoyoverseAttempt.captcha.session_id);return hoyoverseAnswer(res,hoyoverseAttempt.captcha_for==='email_code'?'email':'linked',hoyoverseAttempt.captcha_for);}
    if(p==='/api/v1/me/hoyolab/login/captcha/refresh'){assert.deepEqual(body,{});assert.equal(hoyoverseAttempt.state,'captcha_required');return hoyoverseAnswer(res,'captcha3',hoyoverseAttempt.captcha_for);}
    if(p==='/api/v1/me/hoyolab/login/email'){assert.deepEqual(body,{});assert.equal(hoyoverseAttempt.state,'email_code_required');return hoyoverseAnswer(res,'email','email_code');}
    if(p==='/api/v1/me/hoyolab/login/code'){assert.deepEqual(Object.keys(body),['code']);assert.match(body.code,/^[A-Za-z0-9]{1,16}$/);assert.equal(hoyoverseAttempt.state,'email_code_required');return hoyoverseAnswer(res,'linked');}
   }
   if(p==='/api/v1/me/hoyolab/stoken'&&req.method==='PUT'){assert.deepEqual(Object.keys(body).sort(),['mid','stoken']);assert.ok(verified);stokenPastes.push(body.mid);if(body.mid!=='synthetic-mid')return json(res,{error:'conflict',message:'the mid differs from ltmid_v2 of the linked Cookie'},409);hoyoverseRenewal={renewal_credentials:true,renewal_rejected:false,renewed_at:null};res.writeHead(204);return res.end();}
   if(p==='/api/v1/me/hoyolab/stoken'){assert.equal(req.method,'DELETE');if(!hoyoverseRenewal.renewal_credentials&&!hoyoverseRenewal.renewal_rejected)return json(res,{error:'not_found',message:'resource not found'},404);hoyoverseRenewal={renewal_credentials:false,renewal_rejected:false};res.writeHead(204);return res.end();}
   if(p==='/api/v1/me/hoyolab/verify'){assert.equal(req.method,'POST');assert.deepEqual(body,{});verified=true;res.writeHead(204);return res.end();}
   if(p==='/api/v1/me/passkeys/options')return json(res,{challenge_id:uid(10),options:{publicKey:{challenge:Buffer.from('synthetic-browser-challenge-32-bytes').toString('base64url'),rp:{id:'localhost',name:'Synthetic UI check'},user:{id:Buffer.from('synthetic-user').toString('base64url'),name:user.username,displayName:user.username},pubKeyCredParams:[{type:'public-key',alg:-7}],timeout:60000,authenticatorSelection:{userVerification:'required',residentKey:'preferred'},attestation:'none'}}});
   if(p==='/api/v1/me/passkeys/verify'){
    assert.ok(body.response.response.clientDataJSON);assert.ok(body.response.response.attestationObject);assert.equal(body.response.type,'public-key');
    assert.equal(typeof body.response.id,'string');assert.match(body.response.id,/^[A-Za-z0-9_-]+$/);
    assert.equal(body.response.id,body.response.rawId,'native credential id matches base64url rawId');
    assert.equal(Buffer.from(body.response.rawId,'base64url').toString('base64url'),body.response.rawId);
    credentialId=body.response.rawId;passkeys=[{id:uid(11),label:'Synthetic browser key',created_at:new Date().toISOString(),last_used_at:null}];return json(res,{});
   }
   if(p===`/api/v1/me/passkeys/${uid(11)}`&&req.method==='PATCH'){assert.deepEqual(Object.keys(body),['label']);passkeys[0].label=body.label;res.writeHead(204);return res.end();}
   if(p===`/api/v1/me/passkeys/${uid(11)}`){assert.equal(req.method,'DELETE');passkeyDeletes++;passkeys=[];res.writeHead(204);return res.end();}
   if(p==='/api/v1/me/sessions'){assert.equal(req.method,'GET');return json(res,sessions);}
   if(p==='/api/v1/me/api-tokens'&&req.method==='GET')return json(res,apiTokens);
   if(p==='/api/v1/me/api-tokens'){assert.equal(req.method,'POST');assert.deepEqual(Object.keys(body),['name','scope']);assert.deepEqual(body,{name:'Stream Deck',scope:'run'});const row={id:uid(60),name:body.name,scope:body.scope,created_at:hoursAgo(0),last_used_at:null};apiTokens=[row,...apiTokens];return json(res,{...row,token:'ahd_'+'5'.repeat(64)},201);}
   if(p===`/api/v1/me/api-tokens/${uid(60)}`){assert.equal(req.method,'DELETE');apiTokens=apiTokens.filter(row=>row.id!==uid(60));res.writeHead(204);return res.end();}
   if(p==='/api/v1/me/notifications'&&req.method==='GET')return json(res,{webhook_configured:webhookConfigured,webhook_hint:webhookConfigured?'https://example.test/…':null,webhook_format:'discord',language:'ja',events:{code_available:false,code_redeemed:true,code_action_required:true},app_events:{signed_in:true,code_available:false,code_redeemed:true,code_action_required:true},last_delivery_at:null,last_delivery_ok:null,resin_warn_hours:2,daily_reminder_time:'21:00',weekly_reminder_time:'15:00'});
   if(p==='/api/v1/me/notifications'&&req.method==='PUT'){assert.ok(body.webhook_format);if('webhook_url' in body)webhookConfigured=body.webhook_url!==null;notificationSaves.push(body);res.writeHead(204);return res.end();}
   if(p==='/api/v1/me/settings/export'){assert.equal(req.method,'GET');return json(res,settingsExport);}
   if(p==='/api/v1/me/settings/import/preview'||p==='/api/v1/me/settings/import'){
    assert.equal(req.method,'POST');assert.equal(body.format,'ahd-settings');settingsImports.push({path:p,body});
    const errors=[{field:'version',code:'unsupported'}];
    if(body.version!==1)return p.endsWith('/preview')?json(res,{valid:false,errors}):json(res,{error:'invalid_input',errors},400);
    return json(res,{valid:true,...settingsReport});
   }
   if(p==='/api/v1/admin/notifications'&&req.method==='GET')return json(res,{webhook_configured:false,webhook_hint:null,webhook_format:'discord',language:'ja',events:{},last_delivery_at:null,last_delivery_ok:null});
   if(p==='/api/v1/admin/notifications'&&req.method==='PUT'){res.writeHead(204);return res.end();}
      if(p===`/api/v1/me/sessions/${uid(51)}`){assert.equal(req.method,'DELETE');sessions=sessions.filter(row=>row.id!==uid(51));res.writeHead(204);return res.end();}
   if(p==='/api/v1/me/sessions/revoke-others'){assert.equal(req.method,'POST');assert.deepEqual(body,{});const revoked=sessions.filter(row=>!row.current).length;sessions=sessions.filter(row=>row.current);return json(res,{revoked});}
   if(p==='/api/v1/me/passkeys'){if(passkeyHold)await passkeyHold;if(passkeyFail)return json(res,{error:'unavailable'},503);return json(res,passkeys);}
   if(p==='/api/v1/server-settings'){await settingsGate;return json(res,{timezone_offset:'+09:00',session_ttl_days:7});}
   if(p==='/api/v1/admin/users'){
    if(req.method==='POST'){assert.ok(actor===user);assert.ok(body.username==='synthetic-created');assert.ok(validGenerated(body.temporary_password),'24-character WebCrypto candidate');if(failCreate)return json(res,{error:'unavailable'},503);const created={...other,id:uid(12),username:body.username,must_change_password:true};createdUsers.push(created);return json(res,created,201);}
    // Only stored link health: no UIDs, Cookies or raw upstream errors, just sanitized codes.
    const health=row=>row===other?{verified_at:hoursAgo(50),status_fetched_at:hoursAgo(2),games:[{game_kind:'genshin',automatic:true,setting_status:'ready',last_run:{state:'failed',ended_at:hoursAgo(3),error_code:'network'}},{game_kind:'starrail',automatic:true,setting_status:'ready',last_run:{state:'success',ended_at:hoursAgo(4),error_code:null}}]}:{verified_at:null,status_fetched_at:null,games:[]};
    return json(res,[user,other,secondAdmin,...createdUsers].map(row=>({...row,created_at:hoursAgo(100),link_status:row===other?'verified':'not_configured',automatic_claims:row===other?2:0,needs_attention:row===other,hoyolab:health(row),last_login_at:row===user?hoursAgo(1):null})));
   }
   if(p==='/api/v1/admin/audit'){assert.equal(req.method,'GET');return json(res,[{id:uid(60),action:'user_created',created_at:hoursAgo(1),actor:user.username,target:other.username},{id:uid(61),action:'signed_in',created_at:hoursAgo(2),actor:null,target:null},{id:uid(62),action:'sign_in_failed',created_at:hoursAgo(3),actor:null,target:user.username}]);}
   if(p===`/api/v1/admin/users/${uid(12)}/temporary-password`){assert.equal(req.method,'PUT');assert.ok(validGenerated(body.temporary_password));res.writeHead(204);return res.end();}
   if(p===`/api/v1/admin/users/${other.id}`){
    assert.ok(actor===user);
    if(req.method==='PATCH'){if(adminPatchHold)await adminPatchHold;assert.deepEqual(body,{active:true});other.active=true;res.writeHead(204);return res.end();}
    assert.equal(req.method,'DELETE');assert.ok(body.confirmation===other.username);assert.ok(body.current_password==='synthetic-password-123');adminDeletes++;res.writeHead(202);return res.end();
   }
   // accountsGame: only that game keeps visible UIDs (the other game's UIDs are hidden).
   if(p==='/api/v1/game-accounts')return json(res,accountsGame?accounts.map(a=>a.game_kind===accountsGame?a:{...a,visible:false}):accounts);
   const visibility=accounts.find(a=>p===`/api/v1/game-accounts/${a.id}`);
   if(visibility){assert.equal(req.method,'PATCH');assert.deepEqual(Object.keys(body),['visible']);if(failPatch)return json(res,{error:'unavailable'},503);visibility.visible=body.visible;res.writeHead(204);return res.end();}
   const challengeAccount=accounts.find(a=>p===`/api/v1/game-accounts/${a.id}/challenges`);
   if(challengeAccount){
    assert.equal(req.method,'GET');assert.ok(challengeAccount.visible&&challengeAccount.detected);
    const {game_kind,game_uid,region,visible,detected}=challengeAccount;
    // A server without the endpoint (or without this UID) answers 404: the section disappears.
    if(challengeMode==='missing'){res.writeHead(404);return res.end();}
    if(challengeMode==='failed')return json(res,{game_kind,game_uid,region,visible,detected,modes:null,fetched_at:null,error_code:'upstream:10102',error_at:new Date().toISOString(),stale:true});
    // 5d 2h 30m ahead: the reset countdown reads 5d 3h for the whole test.
    const ends_at=new Date(Date.now()+(5*86400+2*3600+30*60)*1000).toISOString();
    const mode=(id,extra)=>({mode:id,unlocked:null,has_data:true,name:null,starts_at:null,ends_at,stars:null,max_floor:null,max_round:null,difficulty:null,best_seconds:null,battles:null,error_code:null,...extra});
    const modes=game_kind==='genshin'
     ?[mode('spiral_abyss',{unlocked:true,stars:33,max_floor:'12-3',battles:14}),mode('imaginarium_theater',{max_round:8,difficulty:4,stars:6}),mode('stygian_onslaught',{has_data:false,ends_at:null})]
     :[mode('memory_of_chaos',{stars:30,max_floor:'Synthetic floor 12',name:'Synthetic period'}),mode('pure_fiction',{has_data:null,ends_at:null,error_code:'network'}),mode('apocalyptic_shadow',{has_data:false}),mode('anomaly_arbitration',{unlocked:false,has_data:null,ends_at:new Date(Date.now()-60e3).toISOString()})];
    return json(res,{game_kind,game_uid,region,visible,detected,modes,fetched_at:new Date(Date.now()-20*60e3).toISOString(),error_code:null,error_at:null,stale:false});
   }
   const calendarAccount=accounts.find(a=>p===`/api/v1/game-accounts/${a.id}/calendar`);
   if(calendarAccount){
    assert.equal(req.method,'GET');assert.ok(calendarAccount.visible&&calendarAccount.detected);
    const {game_kind,game_uid,region,visible,detected}=calendarAccount;
    if(calendarMode==='missing'){res.writeHead(404);return res.end();}
    if(calendarMode==='failed')return json(res,{game_kind,game_uid,region,visible,detected,items:null,fetched_at:null,error_code:'upstream:10102',error_at:new Date().toISOString(),stale:true});
    if(calendarMode==='error')return json(res,{error:'unavailable'},503);
    // Day-scale offsets half an hour below a whole hour: the countdowns stay put for the whole test.
    const at=seconds=>new Date(Date.now()+seconds*1000).toISOString();
    const item=extra=>({kind:'event',id:null,name:null,version:null,starts_at:null,ends_at:null,finished:null,locked:null,progress:null,progress_total:null,featured:[],...extra});
    // A realistic volume for the layout checks and screenshots: 4 banners, 10 events and 3 announced
    // items over two months, with long names (Genshin), and a shorter Star Rail calendar.
    if(calendarMode==='many'){
     const banner=(kind,name,start,end,five)=>item({kind,name,starts_at:at(start*86400),ends_at:at(end*86400),featured:[{name:five,rarity:5,icon:bannerIcon},{name:'Synthetic Four',rarity:4,icon:null}]});
     const event=(name,start,end,extra)=>item({kind:'event',name,starts_at:start===null?null:at(start*86400),ends_at:at(end*86400),...extra});
     const many=game_kind==='genshin'?[
      banner('character_banner','Synthetic Wish of the Endless Moonlit Tide and the Wandering Archon',-6,15,'Synthetic Five With A Very Long Name'),
      banner('character_banner','Synthetic Second Wish',-6,15,'Synthetic Second Five'),
      banner('weapon_banner',null,-6,15,'Synthetic Blade'),
      banner('chronicled_banner',null,-6,15,'Synthetic Chronicle'),
      event('Synthetic Version Event: A Long Festival Across Seven Nations',-4,16,{finished:false,progress:3,progress_total:10}),
      event('Synthetic Login Event',-6,1,{finished:true}),
      event('Synthetic Combat Trial',-2,3,{finished:false}),
      event('Synthetic Short',-0.5,2),
      event('Synthetic Fishing Challenge with a Rather Long Title',-1,9,{locked:true}),
      event('Synthetic Web Event',-2.1,8),
      event('Synthetic Photo Contest',-3,30),
      event('Synthetic Abyss Season',-20,25),
      event('Synthetic Theater',-9,21,{progress:4,progress_total:8}),
      event('Synthetic Stygian',null,12),
      // Neither a start nor an end is known (2.1.0 summarized Genshin events like this).
      item({kind:'event',name:'Synthetic Undated Record',finished:false}),
      item({kind:'event',name:'Synthetic Undated Leyline',finished:false,progress:0,progress_total:3}),
      banner('character_banner','Synthetic Next Phase Wish',15,36,'Synthetic Next Five'),
      event('Synthetic Next Version Event',17,40),
      event('Synthetic Late Event Announced Early',48,60)
     ]:[
      banner('character_banner','Synthetic Warp',-3,18,'Synthetic Trailblazer'),
      banner('light_cone_banner',null,-3,18,'Synthetic Cone'),
      event('Synthetic Relic Event',-1,5,{finished:false,progress:1,progress_total:3}),
      event('Synthetic Next Warp Event',19,30)
     ];
     return json(res,{game_kind,game_uid,region,visible,detected,items:many,fetched_at:new Date(Date.now()-5*60e3).toISOString(),error_code:null,error_at:null,stale:false});
    }
    const items=game_kind==='genshin'?[
     item({kind:'event',name:'Synthetic Event',starts_at:at(-86400),ends_at:at(86400+5*3600+30*60),finished:false,progress:2,progress_total:3}),
     item({kind:'character_banner',id:1,name:'Synthetic Wish',version:'6.2',starts_at:at(-86400),ends_at:at(2*86400+2*3600+30*60),featured:[{name:'Synthetic Five',rarity:5,icon:bannerIcon},{name:'Synthetic Four',rarity:4,icon:null},{name:'Synthetic Four B',rarity:4,icon:null}]}),
     item({kind:'weapon_banner',starts_at:at(3*86400+30*60),ends_at:at(20*86400)}),
     item({kind:'event',name:'Synthetic Ended',ends_at:at(-60),finished:true})
    ]:[];
    return json(res,{game_kind,game_uid,region,visible,detected,items,fetched_at:new Date(Date.now()-20*60e3).toISOString(),error_code:null,error_at:null,stale:false});
   }
   const historyAccount=accounts.find(a=>p===`/api/v1/game-accounts/${a.id}/resource-history`);
   if(historyAccount){
    assert.equal(req.method,'GET');assert.ok(historyAccount.visible&&historyAccount.detected);
    const {game_kind,game_uid,region,visible,detected}=historyAccount;
    if(historyMode==='missing'){res.writeHead(404);return res.end();}
    if(historyMode==='failed')return json(res,{error:'unavailable'},503);
    // Genshin: 2h unknown, then recovering, then 3h 12m at the cap; Star Rail: nothing recorded.
    const end=Date.now(),week=7*86400,iso=seconds=>new Date(end-(week-seconds)*1000).toISOString();
    const parts=game_kind==='genshin'?[['unknown',7200],['below_cap',week-7200-11520],['at_cap',11520]]:[['unknown',week]];
    let offset=0;const segments=parts.map(([state,seconds])=>{const segment={state,start:iso(offset),end:iso(offset+seconds),seconds};offset+=seconds;return segment;});
    const at_cap_seconds=game_kind==='genshin'?11520:0,unknown_seconds=game_kind==='genshin'?7200:week;
    return json(res,{game_kind,game_uid,region,visible,detected,resource:game_kind==='genshin'?'resin':'trailblaze_power',unit_seconds:game_kind==='genshin'?480:360,max_gap_seconds:5400,window_start:iso(0),window_end:iso(week),sample_count:game_kind==='genshin'?400:0,at_cap_seconds,unknown_seconds,segments});
   }
   const account=accounts.find(a=>p===`/api/v1/game-accounts/${a.id}/status`);
   if(account&&statusMode==='failed')return json(res,{...account,data:null,fetched_at:null,error_code:'network',error_at:new Date().toISOString(),stale:true});
   // 7h 12m minus a few seconds: the countdown rounds up to the displayed minute.
   if(account&&statusMode==='recovering')return json(res,{...account,data:{current_stamina:150,max_stamina:300,stamina_full_at:new Date(Date.now()+(7*3600+12*60+4)*1000).toISOString()},fetched_at:new Date().toISOString(),error_code:null,error_at:null,stale:false});
   if(account&&statusMode==='stale')return json(res,{...account,data:{current_stamina:5,max_stamina:300},fetched_at:new Date(Date.now()-6*3600e3-60e3).toISOString(),error_code:'http:503',error_at:new Date().toISOString(),stale:true});
   if(account){assert.ok(account.visible&&account.detected);return json(res,{...account,data:account.game_kind==='genshin'?{current_resin:actor===user?(account.id===uid(5)?0:31):77,max_resin:200,finished_task_num:0,total_task_num:4,resin_full_at:account.id===uid(5)?'2026-10-17T12:38:00Z':'invalid-date',current_home_coin:510,max_home_coin:2400,home_coin_full_at:'2026-10-19T08:38:40Z',remain_resin_discount_num:2,resin_discount_num_limit:3,max_expedition_num:5,transformer_obtained:true,transformer_ready:true,expeditions:[{status:'Ongoing',remained_time:'30360',avatar_side_icon:avatarIcon},{status:'Finished',remained_time:'0',avatar_side_icon:avatarIcon}]}:{current_stamina:account.id===uid(7)?12:24,max_stamina:300,weekly_cocoon_cnt:1,weekly_cocoon_limit:3,current_rogue_score:2000,max_rogue_score:14000,stamina_full_at:account.id===uid(7)?'2026-10-17T16:52:31Z':null,expeditions:account.id===uid(7)?[{name:'Synthetic assignment',status:'Ongoing',remaining_time:1200,item_url:itemIcon}]:[]},fetched_at:new Date().toISOString(),error_code:null,error_at:null,stale:false});}
   if(p==='/api/v1/code-redemption'){assert.equal(req.method,'GET');return json(res,codeRedemption);}
   if(p==='/api/v1/codes'){assert.equal(req.method,'GET');return json(res,codeCatalogue);}
   if(p==='/api/v1/code-settings'){assert.equal(req.method,'GET');if(!verified)return json(res,{error:'initial_setup_required'},403);return json(res,codeSettings);}
   if(p==='/api/v1/code-history'){assert.equal(req.method,'GET');if(!verified)return json(res,{error:'initial_setup_required'},403);return json(res,codeHistory);}
   const codeSetting=codeSettings.find(s=>p===`/api/v1/code-settings/${s.game_account_id}`);
   if(codeSetting){assert.equal(req.method,'PATCH');assert.deepEqual(Object.keys(body),['mode']);assert.ok(['off','notify','auto'].includes(body.mode));codePatches.push({id:codeSetting.game_account_id,...body});if(body.mode==='auto'&&!codeRedemption.redemption_credentials)return json(res,{error:'invalid_input'},400);codeSetting.mode=body.mode;res.writeHead(204);return res.end();}
   if(p==='/api/v1/code-redemption/codes'){assert.equal(req.method,'POST');assert.match(body.code,/^[A-Z0-9]{6,24}$/);assert.ok(['genshin','starrail'].includes(body.game_kind));codeEntries.push(body);const rows=codeSettings.filter(s=>s.game_kind===body.game_kind&&(!body.game_account_id||s.game_account_id===body.game_account_id));for(const row of rows)codeHistory.unshift({game_account_id:row.game_account_id,game_kind:row.game_kind,game_uid:row.game_uid,code_id:null,code:body.code,source:'manual',state:'pending',updated_at:hoursAgo(0),next_attempt_at:null,redeem_url:null});return json(res,{entries:rows.map(row=>({game_account_id:row.game_account_id,game_uid:row.game_uid,code:body.code,state:'pending'}))},202);}
   if(p==='/api/v1/code-redemption/listed'){assert.equal(req.method,'POST');assert.deepEqual(Object.keys(body),['game_account_ids']);assert.ok(body.game_account_ids.length>0);codeListed.push(body);const accounts=body.game_account_ids.map(id=>{const c=codeRedemption.bulk.find(c=>c.game_account_id===id);assert.ok(c&&c.codes>0,'only UIDs outside auto with codes are sent');for(let i=0;i<c.codes;i++)codeHistory.unshift({game_account_id:id,game_kind:c.game_kind,game_uid:c.game_uid,code_id:null,code:`LISTED${codeListed.length}${i}`,source:'catalogue',state:'pending',updated_at:hoursAgo(0),next_attempt_at:null,redeem_url:null});return {game_account_id:id,game_kind:c.game_kind,game_uid:c.game_uid,queued:c.codes,already_recorded:1,rejected:0};});const queued=accounts.reduce((n,a)=>n+a.queued,0);codeRedemption={...codeRedemption,pending:codeRedemption.pending+queued,bulk:codeRedemption.bulk.map(c=>body.game_account_ids.includes(c.game_account_id)?{...c,codes:0}:c)};return json(res,{accounts,queued,already_recorded:accounts.length,rejected:0},202);}
   if(p==='/api/v1/code-redemption/run'){assert.equal(req.method,'POST');assert.deepEqual(body,{});codeRuns++;codeRedemption={...codeRedemption,action_required:null,action_at:null};return json(res,{started:true},202);}
   if(p==='/api/v1/admin/codes'&&req.method==='GET')return json(res,adminCodes);
   if(p==='/api/v1/admin/codes'){assert.equal(req.method,'PUT');assert.deepEqual(Object.keys(body).sort(),['enabled','interval_minutes']);assert.ok(body.interval_minutes>=60&&body.interval_minutes<=1440);adminCodeSaves.push(body);adminCodes={...adminCodes,...body};codeCatalogue.enabled=body.enabled;res.writeHead(204);return res.end();}
   if(p==='/api/v1/reward-settings'){
    assert.equal(req.method,'GET');
    // Each read after an accepted manual run advances it one state, like the worker would.
    const response=JSON.parse(JSON.stringify(rewardSettings));
    if(runProgress.length>1){runProgress.shift();rewardSettings[0].last_run={id:uid(30),state:runProgress[0],ended_at:runProgress[0]==='success'?new Date().toISOString():null};}
    return json(res,response);
   }
   const setting=rewardSettings.find(s=>p===`/api/v1/reward-settings/${s.id}`);
   if(setting){assert.equal(req.method,'PATCH');assert.deepEqual(Object.keys(body).sort(),['enabled','local_time']);if(failPatch)return json(res,{error:'unavailable'},503);rewardPatches.push({id:setting.id,...body});Object.assign(setting,body,{next_run_at:new Date(Date.now()+86400000).toISOString()});res.writeHead(204);return res.end();}
   if(p===`/api/v1/reward-settings/${uid(20)}/run`){assert.equal(req.method,'POST');assert.deepEqual(body,{});rewardSettings[0].last_run={id:uid(30),state:'queued',ended_at:null};runProgress=[...runPlan];res.writeHead(202);return res.end();}
   if(p==='/api/v1/reward-runs')return json(res,rewardRuns);
   throw new Error('Unexpected implemented-API request: '+req.method+' '+p);
  }
  if(p==='/openapi.json'){assert.equal(req.method,'GET');counts.set(p,(counts.get(p)||0)+1);return json(res,JSON.parse(fs.readFileSync(path.join(root,'docs/dashboard-api.json'),'utf8')));}
  let file;
  if(p==='/settings'){res.writeHead(308,{'Location':'/settings/games'});return res.end();}
  if(['/','/login','/app-login','/dashboard','/events','/settings/games','/settings/bonus','/settings/codes','/settings/link','/settings/security','/settings/notifications','/settings/transfer','/settings/delete','/admin','/about','/docs'].includes(p)){file=path.join(publicDir,'index.html');res.setHeader('Content-Type','text/html');res.setHeader('Content-Security-Policy',csp);}
  else if(p.startsWith('/assets/')){file=path.resolve(publicDir,'.'+p);assert.ok(file.startsWith(path.join(publicDir,'assets')+path.sep));res.setHeader('Content-Type',({'.wasm':'application/wasm','.js':'text/javascript','.css':'text/css','.png':'image/png'})[path.extname(file)]||'application/octet-stream');}
  else {res.writeHead(404);return res.end();}
  res.end(fs.readFileSync(file));
 }catch{failures.push(`${req.method} ${new URL(req.url,origin).pathname}: fixture assertion failed`);json(res,{error:'fixture_failure'},500);}
});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));origin=`http://localhost:${server.address().port}`;
const layoutAuditReportPath=process.env.LAYOUT_AUDIT_REPORT||path.join(root,'target/layout-audit-report.json');
const visualOutDir=process.env.VISUAL_OUT_DIR?path.resolve(process.env.VISUAL_OUT_DIR):null;
const reducedMotionMode=!process.argv.includes('--normal-motion');
// Tracked pre-existing layout audit items on origin/main (logged in layout-audit-report.json
// under `allowlisted`, never silently dropped; any new/untracked violation fails strictly).
const LAYOUT_AUDIT_ALLOWLIST=[];
const auditSession=createAuditReportSession({reportPath:layoutAuditReportPath,allowlist:LAYOUT_AUDIT_ALLOWLIST});
const captureVisual=async(name,opts={fullPage:true})=>{if(!visualOutDir)return;fs.mkdirSync(visualOutDir,{recursive:true});await page.screenshot({path:path.join(visualOutDir,`${name}.png`),...opts});};
const auditLayout=async(scenario,opts={})=>auditSession.check(page,scenario,{consoleErrors:[],pageErrors:[...errors],...opts});
let browser,page,stage='login';const errors=[];
try{
 browser=await chromium.launch({headless:true,args:['--no-sandbox']});
 const context=await browser.newContext({viewport:{width:1280,height:900},timezoneId:'Asia/Tokyo',colorScheme:'dark',reducedMotion:process.argv.includes('--normal-motion')?'no-preference':'reduce'});
 context.setDefaultTimeout(10000);
 await context.addInitScript(()=>{if(!localStorage.getItem('ahd-language'))localStorage.setItem('ahd-language','en');});
 await context.route('**/*',route=>{
  const url=route.request().url();
  // An icon request can be cancelled while it waits (its image removed or the page moving on): ignore that.
  if(url===avatarIcon||url===itemIcon||url===awardIcon||url===bannerIcon)return route.fulfill({status:200,contentType:'image/png',body:fs.readFileSync(path.join(root,'dashboard-ui/assets/favicon.png'))}).catch(error=>{if(!/already handled/.test(error.message))throw error;});
  return (new URL(url).origin===origin?route.continue():route.abort()).catch(error=>{if(!/already handled/.test(error.message))throw error;});
 });
 page=await context.newPage();
 page.on('pageerror',()=>errors.push('browser page error'));
 page.on('console',message=>{if(message.type()==='error'&&/Content Security Policy|unsafe-eval|inline style/i.test(message.text()))errors.push('CSP violation');});
 const button=name=>page.getByRole('button',{name,exact:true});
 const idle=()=>page.waitForFunction(()=>document.querySelector('fieldset.app-shell')?.disabled===false);
 const tabSelection=bar=>page.evaluate(bar=>{const probe=document.createElement('span');probe.style.color='var(--cyan)';document.body.append(probe);const cyan=getComputedStyle(probe).color;probe.remove();const tabs=[...document.querySelectorAll(bar+' [role=tab]')];const ids=test=>tabs.filter(test).map(tab=>tab.id);return {selected:ids(tab=>tab.getAttribute('aria-selected')==='true'),looks:ids(tab=>{const style=getComputedStyle(tab);return style.color===cyan||style.borderBottomColor===cyan;}),hovered:ids(tab=>tab.matches(':hover'))};},bar);
 // Exactly one tab carries aria-selected and exactly that one looks selected.
 const oneTabLooksSelected=async(bar,id,message)=>{const looks=await tabSelection(bar);assert.deepEqual({selected:looks.selected,looks:looks.looks},{selected:[id],looks:[id]},`${message}: ${JSON.stringify(looks)}`);return looks;};
 const dashboard=async()=>{await page.getByRole('heading',{name:'Dashboard',exact:true}).waitFor();await idle();await page.waitForURL(origin+'/dashboard');};
 const openMenu=async()=>{await page.locator('#ahd-menu-trigger').click();await page.locator('#ahd-menu[open]').waitFor();await page.waitForFunction(()=>Math.abs(document.getElementById('ahd-menu').getBoundingClientRect().right-innerWidth)<1);await page.locator('#ahd-menu').evaluate(async element=>{await Promise.all(element.getAnimations().map(animation=>animation.finished.catch(()=>{})));});};
 const menu=async name=>{await openMenu();const dialog=await page.locator('#ahd-menu').elementHandle();await page.locator('#ahd-menu').getByRole('button',{name,exact:true}).click();await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});await dialog.evaluate(async element=>{await Promise.all(element.getAnimations().map(animation=>animation.finished.catch(()=>{})));});await dialog.dispose();await idle();};
 const settings=async key=>{await menu('Settings');await page.locator('#settings-tab-'+key).click();await idle();};
 const signIn=async actor=>{await page.locator('#login-username').fill(actor.username);await page.locator('#login-password').fill('synthetic-password-123');await button('Sign in').click();};
 const change=async(current)=>{if(current!==undefined)await page.locator('#current-password').fill(current);for(const id of ['new-password','confirm-password'])await page.locator('#'+id).fill('synthetic-permanent-password-123');await button('Change password').click();await idle();};
 // Test every owning PasswordInput, without reading a secret into assertion diagnostics.
 const eyes=async ids=>{
  for(const id of ids){
   const input=page.locator('#'+id),eye=page.locator('button[aria-controls="'+id+'"]');
   await input.fill('synthetic-eye-password');
   assert.equal(await input.getAttribute('type'),'password');
   assert.equal(await eye.getAttribute('aria-label'),'Show password');
   await eye.click();assert.equal(await input.getAttribute('type'),'text');
   assert.equal(await eye.getAttribute('aria-pressed'),'true');
   await input.fill('synthetic-eye-password-two');
   assert.equal(await input.getAttribute('type'),'text','nonempty typing preserves explicit reveal');
   await eye.click();await page.waitForFunction(id=>document.getElementById(id)?.type==='password',id);
   await eye.click();await page.waitForFunction(id=>document.getElementById(id)?.type==='text',id);
   await page.evaluate(()=>window.dispatchEvent(new Event('blur')));
   await page.waitForFunction(id=>document.getElementById(id)?.type==='password',id);
   await eye.click();
   await page.evaluate(()=>{Object.defineProperty(document,'hidden',{configurable:true,value:true});document.dispatchEvent(new Event('visibilitychange'));delete document.hidden;});
   await page.waitForFunction(id=>document.getElementById(id)?.type==='password',id);
   await eye.click();await page.keyboard.press('Tab');
   await page.waitForFunction(id=>document.getElementById(id)?.type==='password',id);
   await input.fill('');
  }
 };
 await page.goto(origin);
 await page.locator('#login-username').waitFor();
 await page.waitForURL(origin+'/login');
 assert.equal(new URL(page.url()).hash,'','auth routes do not use hashes');
 await page.goto(origin+'/settings/security');
 await page.locator('#login-username').waitFor();await page.waitForURL(origin+'/login');
 assert.equal(await page.locator('#current-password').count(),0,'direct private URL cannot bypass login');
 await page.locator('.wordmark').getByText('AHD',{exact:true}).waitFor();
 // The supplied central motif is a real transparent asset, not a CSS background/mask.
 const brandIcon=page.locator('.wordmark img');
 assert.equal(await brandIcon.getAttribute('alt'),'','adjacent AHD text names the brand once');
 assert.equal(await page.locator('head link[rel="icon"]').getAttribute('type'),'image/png');
 assert.equal(await page.locator('head link[rel="icon"]').getAttribute('sizes'),'32x32');
 const iconPixels=await page.evaluate(async()=>{
  const sources=[document.querySelector('.wordmark img').src,document.querySelector('head link[rel="icon"]').href];
  return Promise.all(sources.map(async src=>{
   const image=new Image();image.src=src;await image.decode();
   const canvas=document.createElement('canvas');canvas.width=image.width;canvas.height=image.height;
   const context=canvas.getContext('2d');context.drawImage(image,0,0);
   const pixels=context.getImageData(0,0,image.width,image.height).data;
   const alpha=(x,y)=>pixels[(y*image.width+x)*4+3];
   return {size:[image.width,image.height],corners:[alpha(0,0),alpha(image.width-1,0),alpha(0,image.height-1),alpha(image.width-1,image.height-1)],center:alpha(image.width/2,image.height/2),softEdge:pixels.some((value,index)=>index%4===3&&value>0&&value<255)};
  }));
 });
 for(const [i,size] of [256,32].entries()){
  assert.deepEqual(iconPixels[i].size,[size,size]);assert.deepEqual(iconPixels[i].corners,[0,0,0,0]);
  assert.equal(iconPixels[i].center,255);assert.ok(iconPixels[i].softEdge,'antialiased transparency survives production bundling');
 }
 const brandBox=await brandIcon.boundingBox(),brandTextBox=await page.locator('.wordmark span').boundingBox();
 assert.equal(brandBox.width,36);assert.equal(brandBox.height,36);
 assert.ok(brandBox.x+brandBox.width<brandTextBox.x&&Math.abs(brandBox.y+brandBox.height/2-brandTextBox.y-brandTextBox.height/2)<1,'icon precedes and centers on AHD');
 await page.waitForFunction(()=>document.fonts.size>=2);
 assert.ok(await page.evaluate(async()=>{await document.fonts.ready;return [...document.fonts].filter(f=>f.status==='loaded').length>=2;}),'self-hosted UI and wordmark fonts load');
 assert.equal(await page.getByText('Please sign in.',{exact:true}).count(),0,'no redundant login instructions');
 const usernameBox=await page.locator('#login-username').boundingBox(),passwordBox=await page.locator('#login-password').boundingBox(),submitBox=await button('Sign in').boundingBox();
 assert.ok(usernameBox.height>=48&&passwordBox.height>=48,'default text and password controls share the AHD size');
 assert.ok(Math.abs(submitBox.width-passwordBox.width)<1&&submitBox.y-passwordBox.y-passwordBox.height>=24,'full-width submit and password gap');
 assert.ok(await button('Sign in').evaluate(e=>getComputedStyle(e).backgroundImage.includes('linear-gradient')),'stable data attributes style the CSS-module button');
 assert.equal(await page.locator('#login-username').count(),1,'both methods share one username');
 assert.equal(await page.locator('a.skip-link').count(),1,'login page renders a skip link');
 assert.equal(await page.locator('main#content[tabindex="-1"]').count(),1,'login page exposes main#content target');
 assert.equal(await page.locator('a.wordmark').count(),0,'signed-out header wordmark is not a link');
 assert.equal(await page.locator('span.wordmark').evaluate(e=>getComputedStyle(e).cursor),'default');
 // Theme and language controls are available before sign-in, and light primary CTAs use calibrated colors.
 await page.locator('#gate-theme').selectOption('light');
 await page.waitForFunction(()=>document.documentElement.getAttribute('data-theme')==='light');
 const lightPrimary=await button('Sign in').evaluate(e=>{const s=getComputedStyle(e);return {bg:s.backgroundImage,color:s.color};});
 assert.ok(lightPrimary.bg.includes('rgb(178, 17, 146)')&&lightPrimary.bg.includes('rgb(0, 114, 127)'),'light primary CTA uses calibrated gradient');
 assert.equal(lightPrimary.color,'rgb(255, 255, 255)','light primary CTA uses white text');
 await button('Sign in').hover();
 await page.waitForFunction(()=>{const el=[...document.querySelectorAll('button')].find(b=>b.textContent.trim()==='Sign in');if(!el)return false;const bg=getComputedStyle(el).backgroundImage;return bg.includes('rgb(152, 14, 125)')&&bg.includes('rgb(0, 94, 105)');});
 await page.mouse.move(0,0);
 await page.locator('#gate-language').selectOption('ja');
 await page.waitForFunction(()=>document.documentElement.getAttribute('lang')==='ja');
 await page.locator('#gate-language').selectOption('en');
 await page.locator('#gate-theme').selectOption('dark');
 await page.waitForFunction(()=>document.documentElement.getAttribute('lang')==='en'&&document.documentElement.getAttribute('data-theme')==='dark');
 await page.locator('#gate-theme').selectOption('system');
 await page.waitForFunction(()=>document.documentElement.getAttribute('data-theme')==='dark');
 await eyes(['login-password']);
 const passkeyButton=page.locator('#login-passkey');
 assert.equal(await passkeyButton.count(),1);
 const passkeyBox=await passkeyButton.boundingBox();
 assert.ok(passkeyBox.y>submitBox.y+submitBox.height,'passkey alternative is below Sign in');
 assert.ok(Math.abs(passkeyBox.width-submitBox.width)<1,'passkey alternative is full width');
 // Blank username submission preserves typed password, marks username invalid, and focuses it.
 await page.locator('#login-username').fill('');
 await page.locator('#login-password').fill('keep-typed-password');
 await button('Sign in').click();
 assert.equal(await page.locator('#login-password').inputValue(),'keep-typed-password','blank username keeps typed password');
 assert.equal(await page.locator('#login-username').getAttribute('aria-invalid'),'true','blank username is marked aria-invalid');
 assert.equal(await page.evaluate(()=>document.activeElement?.id),'login-username','focus moves to blank username');
 await page.locator('#login-password').fill('');
 // Unknown usernames and wrong passwords share one non-enumerating error.
 for(const language of ['en','ja']){
  if(language==='ja'){
   await page.evaluate(()=>localStorage.setItem('ahd-language','ja'));await page.reload();
   await page.locator('#login-username').waitFor();await idle();
  }
  for(const [username,password] of [['synthetic-missing-user','synthetic-password-123'],[user.username,'synthetic-wrong-password']]){
   await page.locator('#login-username').fill(username);await page.locator('#login-password').fill(password);
   await button(language==='ja'?'ログイン':'Sign in').click();
   await page.locator('.status.error').getByText(language==='ja'?'ユーザー名かパスワードが違います。':'The username or password is incorrect.',{exact:true}).waitFor();
   await idle();assert.equal(await page.locator('#login-username').count(),1);
   assert.equal(await page.locator('#login-username').inputValue(),username,'a failed sign-in keeps the username');
   assert.ok(await page.locator('#login-password').evaluate(e=>e.value===''),'a failed sign-in clears the password');
  }
 }
 await page.evaluate(()=>localStorage.setItem('ahd-language','en'));await page.reload();
 await page.locator('#login-username').waitFor();await idle();
 for(const [status,message] of [[403,'You do not have access to this action.'],[503,'This feature is not available right now.']]){
  loginFailureStatus=status;await signIn(user);await page.getByText(message,{exact:true}).waitFor();await idle();
  assert.equal(await page.getByText('The username or password is incorrect.',{exact:true}).count(),0);
 }
 loginFailureStatus=0;
 await page.route(origin+'/api/v1/auth/login',route=>route.abort(),{times:1});
 await signIn(user);await page.getByText('The server could not be reached.',{exact:true}).waitFor();await idle();
 const loginAttemptsBefore=counts.get('/api/v1/auth/login'),sessionReadsBefore=counts.get('/api/v1/me');
 await page.locator('#login-username').fill(user.username);
 await page.locator('#login-password').fill('synthetic-password-123');
 const loginRequest=page.waitForRequest(origin+'/api/v1/auth/login');
 await button('Sign in').click();await loginRequest;
 assert.ok(await button('Sign in').isDisabled());
 assert.ok(await page.locator('#login-passkey').isDisabled());
 // Native disabled controls plus the synchronous submission reservation.
 await page.locator('form').dispatchEvent('submit');
 const metadataRequest=page.waitForRequest(origin+'/api/v1/me/hoyolab');allowLogin();await metadataRequest;
 assert.ok(await button('Refresh setup status').isDisabled(),'bootstrap stays busy');
 await button('Refresh setup status').dispatchEvent('click');
 allowSettings();await idle();
 assert.equal(counts.get('/api/v1/auth/login'),loginAttemptsBefore+1);
 assert.equal(counts.get('/api/v1/auth/passkey/options')||0,0);
 assert.equal(counts.get('/api/v1/me'),sessionReadsBefore+1);
 assert.equal(await page.locator('#ahd-menu-trigger').count(),0,'mandatory setup has no ordinary navigation');
 // Setup progress is a read-only list, not tabs: no tab roles, buttons or focus stops.
 const steps=page.locator('ol.setup-steps');
 assert.equal(await steps.getAttribute('aria-label'),'Setup progress');
 assert.equal(await page.getByRole('tablist').count(),0,'setup has no tablist');
 assert.equal(await steps.locator('[role=tab],button,a,[tabindex]').count(),0,'steps are not interactive');
 assert.deepEqual(await steps.locator('li').evaluateAll(items=>items.map(item=>[item.className,item.getAttribute('aria-current'),item.tabIndex])),[['setup-step current','step',-1],['setup-step upcoming',null,-1]]);
 assert.equal(await steps.locator('li[aria-current=step] .step-label').innerText(),'Change password');
 assert.equal(await steps.locator('.visually-hidden').count(),0,'nothing is done yet');
 assert.equal(await steps.locator('li').first().evaluate(e=>getComputedStyle(e).cursor),'default');
 assert.equal(await steps.locator('li').first().evaluate(e=>getComputedStyle(e).borderBottomStyle),'none','no tab-like underline');
 assert.equal(await button('Sign out').count(),1,'setup permits logout');
 assert.equal(await page.locator('#current-password').count(),0,'mandatory setup never requests a login secret');
 assert.equal(await page.locator('#hoyolab-cookie').count(),0,'password gate hides Cookie actions');
 assert.equal(await page.locator('a.wordmark').count(),0,'onboarding header wordmark is not a link');
 assert.equal(await page.locator('span.wordmark').evaluate(e=>[e.tabIndex,getComputedStyle(e).cursor]).then(JSON.stringify),JSON.stringify([-1,'default']));
 assert.equal(await page.locator('#gate-language').count(),1,'onboarding exposes language selector');
 assert.equal(await page.locator('#gate-theme').count(),1,'onboarding exposes theme selector');
 await page.locator('span.wordmark').click();await idle();
 assert.equal(await page.locator('#new-password').count(),1,'brand text cannot bypass onboarding');
 assert.equal(await page.getByRole('heading',{name:'Dashboard',exact:true}).count(),0);
 assert.equal(counts.get('/api/v1/game-accounts')||0,0);
 await eyes(['new-password','confirm-password']);
 // The length rule is shown up front in plain character terms via aria-describedby.
 assert.equal(await page.locator('#new-password-rules').count(),0);
 assert.equal(await page.locator('#new-password-hint').innerText(),'12+ characters');
 assert.equal(await page.locator('#new-password').getAttribute('aria-describedby'),'new-password-hint');
 assert.equal(await page.locator('#new-password-error').count(),0,'no error before input');
 await page.locator('#new-password').fill('short');await page.locator('#new-password').press('Tab');
 assert.equal(await page.locator('#new-password-error').innerText(),'Use at least 12 characters (currently 5).');
 assert.equal(await page.locator('#new-password').getAttribute('aria-invalid'),'true');
 assert.equal(await page.locator('#new-password').getAttribute('aria-describedby'),'new-password-hint new-password-error');
 // Confirm mismatch is reported beside the field and makes no request.
 await page.locator('#new-password').fill('synthetic-permanent-password-123');
 await page.locator('#confirm-password').fill('synthetic-mismatch');
 await button('Change password').click();await idle();
 assert.equal(counts.get('/api/v1/me/password')||0,0);
 assert.equal(await page.locator('#new-password-error').count(),0,'a valid length clears its error');
 assert.equal(await page.locator('#confirm-password-error').innerText(),'The confirmation does not match the new password.');
 assert.equal(await page.locator('#confirm-password').getAttribute('aria-invalid'),'true');
 assert.equal(await page.locator('#confirm-password').getAttribute('aria-describedby'),'confirm-password-error');
 assert.equal(await page.locator('#new-password').inputValue(),'synthetic-permanent-password-123','invalid submissions keep the typed values');
 assert.ok(await page.locator('#confirm-password').evaluate(e=>e===document.activeElement),'focus moves to the problem field');
 await change();
 await page.locator('#hoyolab-cookie').waitFor();
 assert.deepEqual(await steps.locator('li').evaluateAll(items=>items.map(item=>[item.className,item.getAttribute('aria-current')])),[['setup-step done',null],['setup-step current','step']]);
 assert.equal(await steps.locator('li.done').evaluate(e=>e.textContent),'Change password (done)','done state has accessible text');
 assert.equal(await steps.locator('li.done .visually-hidden').evaluate(e=>e.getBoundingClientRect().width<=1),true);
 assert.equal(await page.locator('#new-password').count(),0);
 assert.equal(counts.get('/api/v1/me/password'),1);
 assert.equal(counts.get('/api/v1/game-accounts')||0,0,'incomplete real linkage still gates dashboard');
 assert.equal(counts.get('/api/v1/reward-settings')||0,0);
 assert.equal(await button('Sync UIDs').count(),0,'Sync UIDs appears once the link is verified');
 const cookieHelp=await page.locator('#hoyolab-cookie-help').textContent();
 for(const key of ['ltoken_v2','ltuid_v2','ltmid_v2','hoyolab.com','cookie_token_v2'])assert.ok(cookieHelp.includes(key),'cookie help names '+key);
 assert.equal(await page.locator('#hoyolab-cookie').getAttribute('aria-describedby'),'hoyolab-cookie-help');
 assert.equal(await page.locator('#hoyolab-step').innerText(),'Paste your HoYoLAB Cookie and save it.');
 // The step notice leads with a symbol; the Cookie steps stay folded (the HoYoverse login is the usual way).
 assert.equal(await page.locator('#hoyolab-step > svg[aria-hidden=true]').count(),1);
 assert.ok(await page.locator('details.hint-fold').evaluate(e=>!e.open&&e.querySelector('summary').textContent==='How to get the Cookie'&&e.querySelector('summary').getBoundingClientRect().height>=48));
 assert.equal(await page.locator('.renewal-section .field-hint').count(),0,'what renewal does sits behind the (?)');
 assert.equal(await button('Save').getAttribute('data-style'),'secondary','the HoYoverse login is the one primary action');
 assert.equal(await page.locator('#hoyoverse-login').getAttribute('data-style'),'primary');
 assert.equal(await page.locator('#hoyoverse-login').innerText(),'Log in to HoYoverse');
 assert.equal(await page.locator('.advanced-fold').count(),0,'no stoken paste before a HoYoLAB account is linked');
 assert.equal(await button('Verify').getAttribute('data-style'),'secondary');
 assert.ok(await button('Verify').isDisabled(),'nothing to verify before saving');
 assert.equal(await page.getByText('Available',{exact:true}).count(),0,'no unexplained availability metric');
 // A Cookie missing a required name is caught before it is sent.
 await page.locator('#hoyolab-cookie').fill('ltuid_v2=123; ltoken_v2=synthetic-browser-token');
 await button('Save').click();
 assert.equal(await page.locator('#hoyolab-cookie-error').innerText(),'These Cookies are missing: ltmid_v2');
 assert.equal(await page.locator('#hoyolab-cookie').getAttribute('aria-invalid'),'true');
 assert.equal(await page.locator('#hoyolab-cookie').getAttribute('aria-describedby'),'hoyolab-cookie-help hoyolab-cookie-error');
 assert.equal(counts.get('/api/v1/me/hoyolab/cookie')||0,0,'an incomplete Cookie is not sent');
 // A redemption token without its account is named before it is sent (the server refuses it).
 await page.locator('#hoyolab-cookie').fill('ltuid_v2=123; ltoken_v2=synthetic-browser-token; ltmid_v2=synthetic-mid; cookie_token_v2=v2_synthetic');
 await button('Save').click();
 assert.equal(await page.locator('#hoyolab-cookie-error').innerText(),'These Cookies are missing: account_id_v2');
 assert.equal(counts.get('/api/v1/me/hoyolab/cookie')||0,0,'a token without its account is not sent');
 await page.locator('#hoyolab-cookie').fill('ltuid_v2=123; ltoken_v2=synthetic-browser-token; ltmid_v2=synthetic-mid');
 assert.equal(await page.locator('#hoyolab-cookie-error').count(),0,'a complete Cookie clears the error');
 const cookieField=await page.locator('#hoyolab-cookie').elementHandle();
 const meBeforeSave=counts.get('/api/v1/me');
 await button('Save').click();await idle();
 assert.ok(await page.locator('#hoyolab-cookie').evaluate(e=>e.value===''));
 await page.locator('.status.success').getByText('Cookie save accepted. Run Verify next.',{exact:true}).waitFor();
 assert.equal(await page.locator('#hoyolab-step').innerText(),'Cookie saved. Run Verify next.');
 assert.equal(await button('Verify').getAttribute('data-style'),'primary','a saved, unverified cookie makes Verify the primary action');
 assert.equal(await button('Save').getAttribute('data-style'),'secondary');
 assert.equal(await button('Verify').getAttribute('aria-describedby'),'hoyolab-step');
 assert.equal(counts.get('/api/v1/me'),meBeforeSave+1,'the setup gate is re-read after saving');
 assert.ok(await cookieField.evaluate(e=>e.isConnected),'refreshing the gate keeps the setup form mounted (no Loading screen)');
 await cookieField.dispose();
 await button('Verify').click();await dashboard();
 await page.locator('.status.success').getByText('Verified; game accounts are synced.',{exact:true}).waitFor();
 assert.equal(counts.get('/api/v1/me/hoyolab/verify'),1);
 stage='dashboard';
 // Dark desktop renders both real game cards, not a screenshot fixture.
 const genshin=page.locator('#game-panel-genshin'),starrail=page.locator('#game-panel-starrail');
 await genshin.locator('.resource strong').getByText('0',{exact:true}).waitFor();
 await starrail.locator('.resource strong').getByText('12',{exact:true}).waitFor();
 assert.equal(await page.locator('html').getAttribute('data-theme'),'dark');
 assert.equal(await genshin.getAttribute('role'),'region');
 // Card times are short: another day keeps its date but no time zone; the full datetime is the tooltip.
 assert.equal(await genshin.locator('time.recovery-at').innerText(),'10/17 21:38');
 assert.equal(await genshin.locator('time.recovery-at').getAttribute('title'),'10/17 21:38 JST');
 assert.equal(await starrail.locator('time.recovery-at').innerText(),'10/18 01:52','local date rollover uses 24-hour time');
 assert.doesNotMatch(await genshin.locator('time.recovery-at').evaluate(e=>getComputedStyle(e).fontFamily),/Orbitron/);
 assert.equal(await genshin.locator('.recovery-in').innerText(),'Fully recovered','a passed estimate is not a negative countdown');
 assert.equal(await genshin.locator('.eta .visually-hidden').textContent(),'Full recovery at ','the hourglass keeps its label for screen readers');
 // The primary resource is its icon and number; the name is the section's accessible name.
 assert.equal(await genshin.locator('.resource-block').getAttribute('aria-label'),'Resin');
 assert.equal(await starrail.locator('.resource-block').getAttribute('aria-label'),'Trailblaze Power');
 assert.match(await genshin.locator('.resource strong').evaluate(e=>getComputedStyle(e).fontFamily),/Orbitron/);
 // Game marks: decorative beside the game name in the card heading, one distinct shape per game.
 assert.equal(await genshin.locator('.game-title').innerText(),'Genshin Impact');
 const markPath=panel=>panel.locator('.game-title svg.game-mark[aria-hidden=true] path').getAttribute('d');
 assert.ok((await markPath(genshin))&&(await markPath(genshin))!==(await markPath(starrail)),'each game has its own mark');
 // Every icon is either decorative or a named image, and nothing uses an inline style (CSP).
 assert.equal(await page.locator('.dashboard svg:not([aria-hidden=true])').count(),0);
 assert.equal(await page.locator('.dashboard [role=img]').evaluateAll(nodes=>nodes.filter(node=>!node.getAttribute('aria-label')).length),0,'icon-only images have a name');
 assert.equal(await page.locator('.dashboard .game-panel [style]').count(),0);
 // The age of the status sits beside the game title as a clock and a short age; the sentence is read out.
 assert.equal(await genshin.locator('.game-heading .freshness time').innerText(),'just now');
 assert.equal(await genshin.locator('.game-heading .freshness .visually-hidden').textContent(),'Updated just now');
 assert.equal(await genshin.locator('.game-heading .freshness time').getAttribute('aria-hidden'),'true');
 assert.equal(await genshin.locator(':scope > .refresh-row').count(),0,'the status age is not repeated below the card');
 // Today's claim per game sits beside the one claim control, above the game cards.
 const claimSummary=page.locator('.page-intro #claim-summary');
 await claimSummary.waitFor();
 assert.equal(await claimSummary.getAttribute('aria-label'),"Today's login bonuses");
 // One chip per game: the game mark (its name is read out), a status symbol and the word.
 assert.deepEqual(await claimSummary.locator('li').evaluateAll(chips=>chips.map(chip=>[chip.dataset.game,chip.dataset.state,chip.querySelector('.status-mark').dataset.status,chip.textContent.replace(/\s+/g,' ').trim(),chip.querySelectorAll('svg[aria-hidden=true]').length])),[['genshin','pending','open','Genshin Impact Not received',2],['starrail','success','done','Honkai: Star Rail Received',2]]);
 assert.equal(await page.locator('.page-intro #claim-now').evaluate(node=>node.textContent),'Claim now (login bonuses)','the short label keeps "login bonuses" in its accessible name');
 // The login bonus behind the claim control is read before the per-game history and endgame reads.
 await starrail.locator('section.challenge-section li.challenge').first().waitFor();
 const firstRead=suffix=>[...counts.keys()].findIndex(key=>key.endsWith(suffix));
 assert.ok(firstRead('/api/v1/reward-settings')>=0,'reward settings were read');
 for(const later of ['/resource-history','/challenges'])assert.ok(firstRead('/api/v1/reward-settings')<firstRead(later),'reward settings before '+later);
 // Icon tiles: a short visible name (the full name is read out), the value, then pips, a bar or a status symbol.
 const tile=(panel,id)=>panel.locator(`.tile[data-tile=${id}]`);
 const compact=async locator=>(await locator.innerText()).replace(/\s+/g,'');
 const pipsOn=locator=>locator.locator('.pips i').evaluateAll(pips=>pips.map(pip=>pip.dataset.on));
 assert.deepEqual(await genshin.locator('.tile[data-tile]').evaluateAll(tiles=>tiles.map(node=>node.dataset.tile)),['coin','daily','discount','transformer']);
 assert.deepEqual(await starrail.locator('.tile[data-tile]').evaluateAll(tiles=>tiles.map(node=>node.dataset.tile)),['reserve','training','simulated','echo'],'Divergent Universe stays out until it is unlocked');
 assert.equal(await tile(genshin,'discount').locator('.tile-h .visually-hidden').textContent(),'Weekly boss discounts');
 assert.equal(await tile(genshin,'discount').locator('.tile-h span[aria-hidden=true]').textContent(),'Boss discount');
 assert.equal(await tile(genshin,'discount').locator('.tile-v .visually-hidden').textContent(),'2/3 left');
 assert.deepEqual(await pipsOn(tile(genshin,'discount')),['true','true','false'],'filled pips are the uses left');
 assert.equal(await tile(genshin,'discount').locator('.pips').getAttribute('aria-hidden'),'true');
 assert.equal(await tile(genshin,'transformer').locator('.status-mark[data-status=done]').innerText(),'Ready');
 assert.equal(await tile(starrail,'echo').locator('.tile-v .visually-hidden').textContent(),'1/3 left');
 assert.deepEqual(await pipsOn(tile(starrail,'echo')),['true','false','false']);
 assert.equal(await compact(tile(starrail,'simulated').locator('.tile-v')),'2000/14000');
 assert.equal(await tile(starrail,'simulated').locator('.status-mark').count(),0,'an unfinished weekly score has no done symbol');
 assert.equal(await compact(tile(genshin,'daily').locator('.tile-v')),'0/4');
 assert.deepEqual(await pipsOn(tile(genshin,'daily')),['false','false','false','false']);
 // Values the payload does not carry are the unknown symbol with its word, never a number or "not received".
 assert.equal(await tile(genshin,'daily').locator('.tile-extra .status-mark').getAttribute('data-status'),'unknown');
 assert.equal(await tile(genshin,'daily').locator('.tile-extra .visually-hidden').textContent(),'Extra commission reward Not fetched');
 assert.equal(await tile(starrail,'reserve').locator('.status-mark[data-status=unknown]').innerText(),'Not fetched');
 assert.equal(await tile(starrail,'reserve').locator('.tile-h span[aria-hidden=true]').textContent(),'Reserve');
 assert.equal(await tile(starrail,'reserve').locator('strong').count(),0,'an unknown value does not use the numeric face');
 assert.deepEqual(await genshin.locator('.expeditions h3 .visually-hidden').allTextContents(),['Expeditions',' 1/5 done']);
 assert.equal(await genshin.locator('.expeditions h3 .group-count').textContent(),'1/5');
 // Realm currency is a tile: number and bar; its date is gone and a passed estimate states the cap.
 assert.equal(await genshin.locator('progress').count(),2);
 assert.equal(await genshin.locator('progress').first().getAttribute('aria-label'),'Resin');
 assert.equal(await compact(tile(genshin,'coin').locator('.tile-v')),'510/2400');
 assert.equal(await tile(genshin,'coin').locator('.cap-badge').innerText(),'At cap');
 assert.equal(await genshin.locator('time.estimate-at').count(),0);
 // Refresh is a circular-arrow icon button at each card's top right.
 assert.equal(await page.locator('.refresh-row button').count(),0);
 for(const [panel,game] of [[genshin,'genshin'],[starrail,'starrail']]){
  const refresh=panel.locator('.game-heading #refresh-'+game);
  assert.equal(await refresh.getAttribute('aria-label'),'Refresh');
  assert.equal(await refresh.locator('svg').count(),1);
  assert.equal((await refresh.innerText()).trim(),'');
  const [card,box,uidBox]=[await panel.boundingBox(),await refresh.boundingBox(),await panel.locator('.uid-select').boundingBox()];
  assert.ok(card.x+card.width-(box.x+box.width)<=32&&box.y<uidBox.y,'refresh sits at the card top right');
  assert.ok(box.width>=44&&box.height>=44,'refresh keeps a touch-size target');
 }
 // Card order: UID, primary resource with full recovery, other stats, then the login bonus.
 for(const panel of [genshin,starrail]){
  const order=await panel.evaluate(card=>['.uid-select','.resource','.recovery-at','.tiles','.bonus-section'].map(selector=>card.querySelector(selector)).map((node,i,nodes)=>i===0||Boolean(nodes[i-1].compareDocumentPosition(node)&Node.DOCUMENT_POSITION_FOLLOWING)));
  assert.deepEqual(order,[true,true,true,true,true],'dashboard card order');
  assert.ok(await panel.locator('.bonus-section #automation-'+(panel===genshin?'genshin':'starrail')).count(),'bonus toggle lives in the last section');
 }
 const expeditionRows=genshin.locator('.expedition');
 assert.equal(await expeditionRows.count(),2);
 assert.equal((await expeditionRows.nth(0).textContent()).replace(/\s+/g,' ').trim(),'Remaining 8h 26m','an ongoing expedition shows only its time left');
 assert.equal(await expeditionRows.nth(0).getAttribute('data-done'),'false');
 assert.equal((await expeditionRows.nth(1).innerText()).trim(),'Finished','a finished expedition shows no zero remaining time');
 assert.equal(await expeditionRows.nth(1).locator('.status-mark').getAttribute('data-status'),'done');
 assert.equal(await genshin.locator('.expedition-icon').first().getAttribute('src'),avatarIcon);
 assert.equal(await genshin.locator('.expedition-icon').first().getAttribute('alt'),'Expedition 1');
 assert.equal(await genshin.locator('.expedition-icon').nth(1).getAttribute('alt'),'Expedition 2');
 assert.equal(await genshin.locator('.expedition-icon').first().getAttribute('referrerpolicy'),'no-referrer');
 assert.equal(await starrail.locator('.expeditions').count(),0,'Star Rail hides expeditions even when its payload contains assignments');
 await page.waitForFunction(()=>[...document.querySelectorAll('.expedition img')].every(image=>image.complete&&image.naturalWidth>0),'official-host icons load under production CSP');
 assert.equal(await starrail.getByRole('heading',{name:'Expeditions',exact:true}).count(),0);
 await page.screenshot({path:path.join(root,'target/ui-dashboard-desktop.png'),fullPage:true});
 for(const [w,h] of [[1280,900],[1024,900],[768,1024],[412,915],[360,800]]){
  await page.setViewportSize({width:w,height:h});await page.evaluate(()=>scrollTo(0,0));
  await auditLayout(`dashboard-normal-en-dark-${w}${reducedMotionMode?'-reduced-motion':''}`);
  await captureVisual(`dashboard-normal-en-dark-${w}`);
 }
 // Long-text resilience probe on a card heading/copy without mutating persisted state.
 await page.setViewportSize({width:360,height:800});
 await page.evaluate(()=>{const h=document.querySelector('#game-panel-genshin h2');if(h){h.dataset.origText=h.textContent;h.textContent='Genshin Impact SuperLongLocalizedServerRegionTitleWithoutSpaces2026';}});
 await auditLayout('dashboard-long-text-360');
 await page.evaluate(()=>{const h=document.querySelector('#game-panel-genshin h2');if(h&&h.dataset.origText!==undefined){h.textContent=h.dataset.origText;delete h.dataset.origText;}});
 await page.setViewportSize({width:1280,height:900});
 await starrail.waitFor({state:'visible'});
 await genshin.locator('img.expedition-icon').first().dispatchEvent('error');
 await genshin.locator('span.expedition-icon[role=img]').waitFor();
 assert.equal(await genshin.locator('span.expedition-icon').getAttribute('aria-label'),'Expedition 1','failed icon keeps its accessible label');
 const gbox=await genshin.boundingBox(),sbox=await starrail.boundingBox();
 assert.ok(Math.abs(gbox.y-sbox.y)<2&&sbox.x>gbox.x+gbox.width,'desktop dual columns');
 assert.equal(await page.locator('#selected-genshin option').count(),2);
 assert.equal(await page.locator('#selected-starrail option').count(),2);
 assert.ok(await genshin.locator('.status-metadata').isHidden(),'technical data is collapsed by default');
 await genshin.locator('details.status-details > summary').getByText('Details',{exact:true}).click();
 assert.ok(await genshin.locator('.status-metadata').isVisible(),'all stored metadata stays available');
 assert.equal(await genshin.locator('details:not(.fold)').count(),1,'one fetch-details disclosure per card (the cap history is its own fold)');
 await genshin.locator('details.status-details > summary').click();
 for(const n of [3,4])assert.equal(counts.get('/api/v1/game-accounts/'+uid(n)+'/status')||0,0);
 // Endgame summary: one row per mode between the status and the login bonus, read after the status.
 for(const n of [3,4])assert.equal(counts.get('/api/v1/game-accounts/'+uid(n)+'/challenges')||0,0,'hidden or undetected UIDs never load challenges');
 const genshinChallenges=genshin.locator('section.challenge-section');
 await genshinChallenges.getByRole('heading',{name:'Endgame',exact:true,level:3}).waitFor();
 await genshinChallenges.locator('li.challenge').first().waitFor();
 await starrail.locator('section.challenge-section li.challenge').first().waitFor();
 assert.ok(await genshin.evaluate(panel=>{const c=panel.querySelector('.challenge-section'),b=panel.querySelector('.bonus-section');return !!(c.compareDocumentPosition(b)&Node.DOCUMENT_POSITION_FOLLOWING);}),'challenges sit above the login bonus');
 // Per tile: mode, name, reset (as read out), the score icon's name and count, what was reached (as read out), the status symbol.
 const challengeRows=async section=>section.locator('li.challenge').evaluateAll(rows=>rows.map(row=>{const text=selector=>row.querySelector(selector)?.textContent??null;return [row.dataset.mode,text('.challenge-name'),text('.challenge-reset .visually-hidden')??text('.challenge-reset'),row.querySelector('.challenge-score [role=img]')?.getAttribute('aria-label')??null,text('.challenge-score strong'),text('.challenge-progress .visually-hidden')??text('.challenge-progress'),row.querySelector('.challenge-progress .status-mark')?.dataset.status??null];}));
 assert.deepEqual(await challengeRows(genshinChallenges),[
  ['spiral_abyss','Spiral Abyss','Resets in 5d 3h','Stars','33','Reached 12-3',null],
  ['imaginarium_theater','Imaginarium Theater','Resets in 5d 3h','Medals','6','Act 8 · Difficulty 4',null],
  ['stygian_onslaught','Stygian Onslaught',null,null,null,'Not attempted','open']]);
 const starrailChallenges=starrail.locator('section.challenge-section');
 assert.deepEqual(await challengeRows(starrailChallenges),[
  ['memory_of_chaos','Memory of Chaos','Resets in 5d 3h','Stars','30','Reached Synthetic floor 12',null],
  ['pure_fiction','Pure Fiction',null,null,null,'Fetch failed','failed'],
  ['apocalyptic_shadow','Apocalyptic Shadow','Resets in 5d 3h',null,null,'Not attempted','open'],
  ['anomaly_arbitration','Anomaly Arbitration','Period ended',null,null,'Locked','locked']]);
 assert.equal(await genshinChallenges.locator('.challenge-reset span[aria-hidden=true]').first().textContent(),'5d 3h','the visible reset is the hourglass and the time left');
 assert.equal(await genshinChallenges.locator('.challenge-progress span[aria-hidden=true]').first().textContent(),'12-3');
 assert.ok(!(await starrailChallenges.evaluate(node=>node.textContent)).includes('Synthetic period'),'the period name is not shown');
 const reset=genshinChallenges.locator('time.challenge-reset').first();
 assert.ok(Date.parse(await reset.getAttribute('datetime'))>Date.now(),'the reset keeps its machine-readable end');
 assert.match(await reset.getAttribute('title'),/^\d\d\/\d\d \d\d:\d\d JST$/);
 assert.equal(await starrailChallenges.locator('.challenge-progress.quiet').count(),3,'unavailable, not attempted and locked modes are quieter');
 assert.equal(await genshinChallenges.locator('.freshness').count(),0,'when the records were fetched is in the details');
 assert.match(await genshin.locator('.status-metadata').evaluate(node=>node.textContent),/Endgame fetched\d\d\/\d\d \d\d:\d\d JST/);
 // One fold per card holds the fetch details, the endgame fetch time and the bonus state.
 assert.deepEqual(await genshin.locator('.status-metadata dt').allTextContents(),['UID','Server','Last fetched','Endgame fetched','Bonus auth status','Bonus checked','Last run state']);
 assert.equal(await genshinChallenges.locator('.warning').count(),0);
 assert.ok(!(await starrailChallenges.innerText()).includes('network'),'raw per-mode codes stay out of the card');
 // Events and banners are not tied to a UID: they moved to the events page, so the dashboard
 // neither reads nor shows a calendar.
 assert.equal([...counts.keys()].filter(key=>key.endsWith('/calendar')).length,0,'the dashboard loads no calendar');
 assert.equal(await page.locator('.calendar-section, .event-timeline, .event-list, .event-chips').count(),0,'the dashboard shows no calendar');
 // Fetch details close each card: its last element, after the endgame summary and login bonus.
 const detailsLast=()=>Promise.all([genshin,starrail].map(panel=>panel.evaluate(card=>{const last=card.lastElementChild;return Boolean(last?.matches('details.status-details'))&&card.querySelectorAll('details.status-details').length===1&&['.challenge-section','.bonus-section'].every(selector=>{const section=card.querySelector(selector);return !section||Boolean(section.compareDocumentPosition(last)&Node.DOCUMENT_POSITION_FOLLOWING);});})));
 assert.equal(await genshin.locator('.challenge-section, .bonus-section').count(),2,'every section the details must follow is shown');
 assert.deepEqual(await detailsLast(),[true,true],'fetch details are the last element of each game card');
 // Time at cap over 7 days: under the resin (or Trailblaze Power) block, stored data only.
 for(const n of [3,4])assert.equal(counts.get('/api/v1/game-accounts/'+uid(n)+'/resource-history')||0,0,'hidden or undetected UIDs never load the history');
 const genshinHistory=genshin.locator('.cap-history');
 const historyFold=genshinHistory.locator('details.fold');
 await historyFold.locator('summary .fold-aside').waitFor();
 assert.ok(await genshin.evaluate(panel=>{const h=panel.querySelector('.cap-history'),r=panel.querySelector('.resource-block'),t=panel.querySelector('.tiles');return h.previousElementSibling===r&&Boolean(h.compareDocumentPosition(t)&Node.DOCUMENT_POSITION_FOLLOWING);}),'the history sits between the resin and the tiles');
 // Folded (shared Fold): closed by default, the header row keeps the icon, the title and the total.
 assert.equal(await historyFold.evaluate(e=>e.open),false,'the cap history starts closed');
 assert.equal(await historyFold.getAttribute('data-section'),'dashboard/cap-history/genshin');
 assert.equal(await historyFold.locator('summary .fold-title').innerText(),'At cap, 7 days');
 assert.equal(await historyFold.locator('summary .fold-aside').innerText(),'3h 12m');
 assert.equal(await historyFold.locator('summary .fold-count').count(),0,'a total, not a count');
 assert.ok(await genshinHistory.locator('svg.cap-timeline').isHidden(),'the timeline waits inside the fold');
 assert.ok((await historyFold.locator('summary').boundingBox()).height>=48,'the header row is a full touch target');
 assert.equal(await page.evaluate(()=>localStorage.getItem('ahd-section:dashboard/cap-history/genshin')),null);
 await historyFold.locator('summary').click();
 await genshinHistory.locator('svg.cap-timeline').waitFor();
 assert.equal(await historyFold.evaluate(e=>e.open),true);
 assert.equal(await page.evaluate(()=>localStorage.getItem('ahd-section:dashboard/cap-history/genshin')),'open','the open state is remembered on this device');
 // The header row is the native summary: Enter and Space toggle it too, and the state follows.
 await historyFold.locator('summary').focus();await page.keyboard.press('Enter');
 await page.waitForFunction(()=>localStorage.getItem('ahd-section:dashboard/cap-history/genshin')==='closed');
 assert.equal(await historyFold.evaluate(e=>e.open),false,'Enter closes it');
 await page.keyboard.press(' ');
 await page.waitForFunction(()=>localStorage.getItem('ahd-section:dashboard/cap-history/genshin')==='open');
 assert.equal(await historyFold.evaluate(e=>e.open),true,'Space opens it');
 assert.ok(await historyFold.locator('summary').evaluate(e=>e===document.activeElement),'focus stays on the header row');
 assert.deepEqual(errors,[]);
 assert.equal(await genshinHistory.locator('.cap-axis, .cap-legend').count(),0,'no axis or legend: the states differ by shape');
 assert.equal((await genshinHistory.locator('.cap-unknown').innerText()).trim(),'Unknown 2h 00m','unknown time is named when there is some');
 assert.deepEqual(await genshinHistory.locator('rect.cap-segment').evaluateAll(rects=>rects.map(rect=>[rect.dataset.state,rect.getAttribute('height')])),[['unknown','100%'],['below_cap','28%'],['at_cap','100%']],'recovering is a thin line; at cap and unknown fill the height');
 assert.deepEqual(await genshinHistory.locator('rect.cap-segment').evaluateAll(rects=>rects.map(rect=>[rect.dataset.state,Math.round(parseFloat(rect.getAttribute('width'))*10)/10])),[['unknown',1.2],['below_cap',96.9],['at_cap',1.9]]);
 assert.equal(await genshinHistory.locator('svg.cap-timeline').getAttribute('aria-hidden'),'true','the timeline is decorative; the sentence carries it');
 assert.equal(await genshinHistory.locator('p.visually-hidden').textContent(),'Resin was at its cap for 3h 12m in the last 7 days, recovering for 6d 18h, and unknown (no records) for 2h 00m.');
 assert.ok(await genshinHistory.evaluate(node=>{const box=node.getBoundingClientRect(),bar=node.querySelector('svg.cap-timeline').getBoundingClientRect();return bar.width>=box.width-1&&bar.height>=10;}),'the timeline spans the card');
 // The (?) help (shared HelpTip) names the shapes of the legend-free timeline.
 const capHelp=genshinHistory.locator('.help'),capHelpButton=capHelp.locator('button.help-button'),capTip=capHelp.locator('.help-tip');
 assert.equal(await capHelpButton.getAttribute('aria-label'),'Help: At cap, 7 days');
 assert.equal(await capHelpButton.getAttribute('aria-expanded'),'false');
 assert.equal(await capHelpButton.getAttribute('title'),null,'no native tooltip: touch screens cannot reach it');
 assert.ok(await capHelpButton.evaluate(button=>{const r=button.getBoundingClientRect();return r.width>=44&&r.height>=44;}),'a 44px target');
 assert.equal(await capTip.count(),0);
 await capHelpButton.click();
 await capTip.getByText('Time at the cap in the last 7 days. Tall bar: at cap; thin bar: recovering; stripes: no records.',{exact:true}).waitFor();
 assert.equal(await capHelpButton.getAttribute('aria-expanded'),'true');
 assert.equal(await capHelp.locator('[role=status]').getAttribute('id'),await capHelpButton.getAttribute('aria-controls'),'the text appears in the live region the button controls');
 assert.ok(await capTip.evaluate(tip=>{const r=tip.getBoundingClientRect();return r.left>=7.5&&r.right<=document.documentElement.clientWidth-7.5;}),'the tip stays inside the viewport');
 assert.ok(await capHelpButton.evaluate(button=>button===document.activeElement));
 await page.keyboard.press('Escape');await capTip.waitFor({state:'detached'});
 assert.equal(await capHelpButton.getAttribute('aria-expanded'),'false','Escape closes it');
 assert.ok(await capHelpButton.evaluate(button=>button===document.activeElement),'and keeps focus on the button');
 assert.equal(await historyFold.evaluate(e=>e.open),true,'Escape in the help leaves the fold open');
 await capHelpButton.click();await capTip.waitFor();
 await capHelpButton.click();await capTip.waitFor({state:'detached'});
 await capHelpButton.click();await capTip.waitFor();
 await page.locator('h1').click();await capTip.waitFor({state:'detached'});
 assert.equal(await capHelpButton.getAttribute('aria-expanded'),'false','a press outside closes it');
 await capHelpButton.click();await capTip.waitFor();
 await page.keyboard.press('Tab');await capTip.waitFor({state:'detached'});
 assert.equal(await capHelpButton.getAttribute('aria-expanded'),'false','tabbing out closes the help tip');
 assert.deepEqual(errors,[]);
 // Nothing recorded yet: the empty state stays visible on one line, with nothing to fold.
 await starrail.locator('.cap-history .cap-history-head').getByText('No history recorded yet.',{exact:true}).waitFor();
 assert.equal(await starrail.locator('.cap-history details.fold').count(),0,'an empty state is not folded away');
 assert.equal(await starrail.locator('.cap-history svg.cap-timeline').count(),0,'nothing recorded draws no timeline');
 // While the new UID's endgame read is held, its section says it is loading.
 let releaseQueued,heldQueued=0;const queuedGate=new Promise(resolve=>{releaseQueued=resolve;});
 const queuedPaths=[`/api/v1/game-accounts/${uid(6)}/challenges`];
 const holdQueued=async route=>{heldQueued++;try{await queuedGate;await route.fallback();}finally{heldQueued--;}};
 const queuedRoute=url=>queuedPaths.includes(url.pathname);
 await page.route(queuedRoute,holdQueued);
 await page.locator('#selected-genshin').selectOption(uid(6));
 await genshin.locator('.resource strong').getByText('31',{exact:true}).waitFor();
 for(const section of ['section.challenge-section']){
  await genshin.locator(section).getByText('Loading…',{exact:true}).waitFor();
  assert.ok(!(await genshin.locator(section).innerText()).includes('not been fetched'),section+' queued is not called unfetched');
 }
 assert.ok(heldQueued>=1,'the endgame read is really held');
 releaseQueued();
 await genshin.locator('section.challenge-section li.challenge').first().waitFor();
 while(heldQueued>0)await page.waitForTimeout(50);
 await page.unroute(queuedRoute,holdQueued);
 assert.equal(await genshin.locator('time.recovery-at').count(),0,'invalid estimate is not rendered as a date');
 assert.equal(await page.locator('#selected-starrail').inputValue(),uid(7));
 await page.locator('#selected-starrail').selectOption(uid(8));
 await starrail.locator('.resource strong').getByText('24',{exact:true}).waitFor();
 assert.equal(await starrail.locator('time.recovery-at').count(),0,'missing estimate is not invented');
 assert.equal(await starrail.locator('.expeditions').count(),0,'Star Rail also has no empty expedition section');
 assert.equal(await page.locator('#selected-genshin').inputValue(),uid(6));
 // A failed fetch without data reports only the failure; stale data states its age.
 statusMode='failed';await starrail.getByRole('button',{name:'Refresh',exact:true}).click();
 await starrail.getByText('Could not fetch the status (Could not reach HoYoLAB)',{exact:true}).waitFor();
 assert.equal(await starrail.locator('.warning-line[data-status=failed]').count(),1,'a failed fetch carries the failure symbol');
 assert.equal(await starrail.locator('.resource-block, .tile[data-tile]').count(),0,'no value is drawn without data');
 for(const contradiction of ['not the latest','may be out of date','No daily summary','network'])assert.ok(!(await starrail.innerText()).includes(contradiction),'failed fetch without data: '+contradiction);
 await auditLayout('dashboard-failed-en-1280');
 await captureVisual('dashboard-failed-en-1280');
 statusMode='stale';await starrail.getByRole('button',{name:'Refresh',exact:true}).click();
 await starrail.getByText('Data from 6 h ago (HoYoLAB is temporarily unavailable)',{exact:true}).waitFor();
 assert.ok(!(await starrail.innerText()).includes('http:503'),'raw codes stay out of the visible card');
 assert.equal((await starrail.locator('details.status-details > summary').innerText()).replace(/\s+/g,' ').trim(),'Details HoYoLAB is temporarily unavailable','the collapsed details still name the fetch error');
 await starrail.locator('details.status-details > summary').click();
 assert.equal(await starrail.locator('details.status-details[open]').count(),1,'card details expand');
 const expandedDetails=await starrail.locator('details.status-details').innerText();
 assert.ok(!expandedDetails.includes('http:503')&&!/http:\d{3}|upstream:\s*-?\d+/i.test(expandedDetails),'expanded details never leak raw error codes or retcodes');
 await starrail.locator('details.status-details > summary').click();
 assert.equal(await starrail.locator('.game-heading .freshness.stale .visually-hidden').textContent(),'Updated 6 h ago (out of date)','outdated data says so beside the game title');
 assert.equal(await starrail.locator('.warning-line[data-status=warn]').count(),1,'outdated data carries the warning symbol, not the failure symbol');
 assert.deepEqual(await detailsLast(),[true,true],'a failed fetch keeps its details at the card bottom');
 await auditLayout('dashboard-stale-en-1280');
 await captureVisual('dashboard-stale-en-1280');
 // A failed first summary says only why; the refresh button reloads it with the status.
 challengeMode='failed';await starrail.getByRole('button',{name:'Refresh',exact:true}).click();
 await starrail.locator('section.challenge-section').getByText('Could not load the records (The HoYoLAB battle record is private)',{exact:true}).waitFor();
 assert.equal(await starrail.locator('li.challenge').count(),0,'no summary is invented after a failed fetch');
 assert.ok(!(await starrail.locator('section.challenge-section').innerText()).includes('not the latest'),'a failed first fetch is not called outdated');
 challengeMode='missing';await starrail.getByRole('button',{name:'Refresh',exact:true}).click();
 await starrail.locator('section.challenge-section').waitFor({state:'detached'});
 assert.equal(await starrail.getByText('Could not refresh the records',{exact:false}).count(),0,'a missing endpoint is not reported as a failure');
 challengeMode=null;
 statusMode='recovering';await starrail.getByRole('button',{name:'Refresh',exact:true}).click();
 await starrail.locator('.resource strong').getByText('150',{exact:true}).waitFor();
 // The estimate is 7h 12m 4s away, so the countdown turns from 13m to 12m by the clock, without a refetch.
 const statusReads=counts.get('/api/v1/game-accounts/'+uid(8)+'/status');
 assert.equal(await starrail.locator('.recovery-in').innerText(),'in 7h 13m','full recovery also states the time left');
 await starrail.locator('.recovery-in').getByText('in 7h 12m',{exact:true}).waitFor({timeout:10000});
 assert.equal(counts.get('/api/v1/game-accounts/'+uid(8)+'/status'),statusReads,'the countdown moved by the clock alone');
 assert.match(await starrail.locator('time.recovery-at').innerText(),/^(tomorrow )?\d\d:\d\d$/,'today and tomorrow need no date');
 assert.match(await starrail.locator('time.recovery-at').getAttribute('title'),/^\d\d\/\d\d \d\d:\d\d JST$/);
 statusMode=null;await starrail.getByRole('button',{name:'Refresh',exact:true}).click();
 await starrail.locator('.resource strong').getByText('24',{exact:true}).waitFor();
 assert.ok(await page.locator('#refresh-starrail').evaluate(e=>e===document.activeElement),'refresh keeps keyboard focus while and after loading');
 assert.equal(await starrail.locator('.warning').count(),0);
 // With normal statuses again: a failed refresh keeps the shown history and says so; a missing endpoint hides it.
 historyMode='failed';await genshin.getByRole('button',{name:'Refresh',exact:true}).click();
 await genshin.locator('.cap-history').getByText('Could not refresh the cap history (showing the last history)',{exact:true}).waitFor();
 assert.equal(await genshin.locator('.cap-history .fold-aside').innerText(),'3h 12m');
 historyMode='missing';await genshin.getByRole('button',{name:'Refresh',exact:true}).click();
 await genshin.locator('.cap-history').waitFor({state:'detached'});
 // With no history shown, a failure only says that loading failed.
 historyMode='failed';await genshin.getByRole('button',{name:'Refresh',exact:true}).click();
 await genshin.locator('.cap-history').getByText('Could not load the cap history.',{exact:true}).waitFor();
 assert.ok(!(await genshin.locator('.cap-history').innerText()).includes('out of date'),'nothing shown is not called outdated');
 historyMode=null;await genshin.getByRole('button',{name:'Refresh',exact:true}).click();
 await genshin.locator('.cap-history .fold-aside').waitFor();
 await genshin.getByRole('switch').check();await idle();
 assert.deepEqual(rewardPatches.at(-1),{id:uid(20),enabled:true,local_time:'06:00'});
 assert.equal(rewardSettings[1].enabled,false,'automation PATCH cannot change other game');
 // A rejected PATCH leaves no re-render, so the DOM must be reset to the stored value.
 failPatch=true;
 const starrailSwitch=starrail.getByRole('switch');
 await starrailSwitch.click();await idle();
 await page.getByText('This feature is not available right now.',{exact:true}).waitFor();
 assert.equal(await starrailSwitch.isChecked(),false,'failed automation PATCH resets the switch');
 failPatch=false;
 // Drawer is native modal, right aligned, no content shift, keyboard/focus safe.
 await page.evaluate(()=>scrollTo(0,0));
 const before=await page.locator('main.container').boundingBox();
 await openMenu();
 const drawer=page.locator('#ahd-menu'),box=await drawer.boundingBox();
 const hoyolabLink=drawer.getByRole('link',{name:'HoYoLAB',exact:true});
 assert.equal(await hoyolabLink.getAttribute('href'),'https://www.hoyolab.com/home');
 assert.equal(await hoyolabLink.getAttribute('target'),'_blank');
 assert.equal(await drawer.getByRole('button',{name:'HoYoLAB link',exact:true}).count(),0);
 const logoutButton=drawer.getByRole('button',{name:'Sign out',exact:true});
 const logoutBefore=await logoutButton.boundingBox();
 await page.keyboard.press('Tab');await logoutButton.focus();
 const logoutAfter=await logoutButton.boundingBox();
 assert.deepEqual(logoutAfter,logoutBefore,'logout keyboard focus does not move its box');
 const logoutGroup=await drawer.locator('.menu-logout-group').boundingBox();
 assert.ok(Math.abs((logoutAfter.y-logoutGroup.y)-(logoutGroup.y+logoutGroup.height-logoutAfter.y-logoutAfter.height))<1,'logout has equal space between its dividers');
 await page.screenshot({path:path.join(root,'target/ui-menu-desktop.png'),fullPage:true});
 await auditLayout('dashboard-menu-open-1280');
 await captureVisual('dashboard-menu-open-1280',{fullPage:false});
 assert.equal(await logoutButton.evaluate(e=>getComputedStyle(e).outlineOffset),'-3px','focus ring stays inside drawer');
 await page.waitForFunction(()=>!['transparent','rgba(0, 0, 0, 0)'].includes(getComputedStyle(document.getElementById('ahd-menu'),'::backdrop').backgroundColor));
 assert.ok(Math.abs(box.width-304)<1&&Math.abs(box.x+box.width-1280)<1);
 assert.ok(await drawer.evaluate(e=>e.matches(':modal')&&e.contains(document.activeElement)));
 assert.ok(await drawer.evaluate(e=>!['transparent','rgba(0, 0, 0, 0)'].includes(getComputedStyle(e,'::backdrop').backgroundColor)),'modal backdrop is present');
 const after=await page.locator('main.container').boundingBox();
 assert.deepEqual({x:after.x,y:after.y,width:after.width},{x:before.x,y:before.y,width:before.width},'drawer does not shift or resize page content');
 await page.keyboard.press('Tab');assert.ok(await drawer.evaluate(e=>e.contains(document.activeElement)));
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});
 assert.ok(await page.locator('#ahd-menu-trigger').evaluate(e=>e===document.activeElement));
 await openMenu();await page.mouse.click(10,100);await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});
 await openMenu();
 const darkToken=await page.locator('html').evaluate(e=>getComputedStyle(e).getPropertyValue('--canvas'));
 assert.equal(await drawer.getByRole('combobox',{name:'Theme',exact:true}).inputValue(),'system','a first visit follows the system color scheme');
 await drawer.getByRole('combobox',{name:'Theme',exact:true}).selectOption('light');
 await page.waitForFunction(()=>document.documentElement.dataset.theme==='light'&&document.getElementById('theme-color')?.content==='#F5F4F8');
 assert.notEqual(await page.locator('html').evaluate(e=>getComputedStyle(e).getPropertyValue('--canvas')),darkToken);
 await drawer.getByRole('combobox',{name:'Language',exact:true}).selectOption('ja');
 await page.waitForFunction(()=>document.documentElement.lang==='ja'&&localStorage.getItem('ahd-language')==='ja');
 await drawer.getByRole('combobox',{name:'テーマ',exact:true}).waitFor();
 assert.equal(await drawer.getAttribute('aria-label'),'アカウントメニュー');
 assert.equal(await page.locator('#ahd-menu-trigger').getAttribute('aria-label'),'メニューを開く');
 assert.equal(await drawer.getByRole('combobox',{name:'言語',exact:true}).inputValue(),'ja');
 await page.locator('h1').getByText('ダッシュボード',{exact:true}).waitFor();
 assert.equal(await tile(genshin,'coin').locator('.tile-h span[aria-hidden=true]').textContent(),'宝銭','tile names follow the language');
 assert.equal(await tile(genshin,'coin').locator('.tile-h .visually-hidden').textContent(),'洞天宝銭');
 assert.equal(await page.locator('#selected-genshin').inputValue(),uid(6),'language change preserves selected UID');
 assert.equal(await page.locator('#selected-starrail').inputValue(),uid(8));
 // Each fold's first state, recorded in the same task that inserts it (before any paint).
 await page.addInitScript(()=>{window.__ahdFoldFirst={};new MutationObserver(()=>{for(const fold of document.querySelectorAll('details.fold[data-section]'))if(!(fold.dataset.section in window.__ahdFoldFirst))window.__ahdFoldFirst[fold.dataset.section]=fold.open;}).observe(document,{childList:true,subtree:true});});
 await page.reload();await idle();
 await genshin.locator('.cap-history details.fold[open] svg.cap-timeline').waitFor({state:'attached'});
 assert.deepEqual(await page.evaluate(()=>window.__ahdFoldFirst),{'dashboard/cap-history/genshin':true},'the remembered state is there from the first paint');
 assert.equal(await page.locator('html').getAttribute('data-theme'),'light','theme persists across reload (DOM only)');
 assert.equal(await page.locator('html').getAttribute('lang'),'ja');
 await auditLayout('dashboard-1280-light-ja');
 await captureVisual('dashboard-1280-light-ja');
 await openMenu();await drawer.getByRole('combobox',{name:'言語',exact:true}).selectOption('en');
 await drawer.getByRole('combobox',{name:'Theme',exact:true}).waitFor();
 assert.equal(await drawer.getAttribute('aria-label'),'Account menu');
 assert.equal(await page.locator('#ahd-menu-trigger').getAttribute('aria-label'),'Open menu');
 assert.equal(await drawer.getByRole('combobox',{name:'Language',exact:true}).inputValue(),'en');
 await drawer.getByRole('combobox',{name:'Theme',exact:true}).selectOption('dark');
 await page.waitForFunction(()=>document.documentElement.dataset.theme==='dark'&&localStorage.getItem('ahd-theme')==='dark');
 await page.keyboard.press('Escape');await dashboard();
 // About sits directly below the API docs and shows build metadata from Cargo.toml.
 await openMenu();
 const menuEntries=await page.locator('#ahd-menu nav > :is(button,a)').evaluateAll(items=>items.map(item=>item.textContent.trim()));
 assert.deepEqual(menuEntries.slice(-2),['API documentation','About'],'About is the entry right below the API docs');
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});await page.locator('#ahd-menu').evaluate(async element=>{await Promise.all(element.getAnimations().map(animation=>animation.finished.catch(()=>{})));});
 await menu('About');
 await page.waitForURL(origin+'/about');
 await page.getByRole('heading',{name:'About',exact:true,level:1}).waitFor();
 assert.equal(await page.title(),'About – AHD');
 const aboutFacts=await page.locator('.about-facts > div').evaluateAll(rows=>rows.map(row=>[row.querySelector('dt').textContent.trim(),row.querySelector('dd').textContent.trim()]));
 assert.deepEqual(aboutFacts,[['Author','AttODao'],['Version',webVersion],['License',uiLicense],['Source code','git.attodao.cc/AttODao/AttOsHoYoDashboard']]);
 assert.equal(uiLicense,'GPL-3.0-or-later');
 assert.equal(await page.locator('.about-facts a').first().getAttribute('href'),'https://git.attodao.cc/AttODao/AttOsHoYoDashboard/src/branch/main/LICENSE');
 const repoLink=page.locator('.about-facts a').last();
 assert.equal(await repoLink.getAttribute('href'),'https://git.attodao.cc/AttODao/AttOsHoYoDashboard');
 assert.equal(await repoLink.getAttribute('target'),'_blank');
 assert.equal(await page.locator('.about-licenses li').count(),4);
 assert.equal(await page.getByRole('link',{name:'Open Cargo.lock',exact:true}).getAttribute('href'),`https://git.attodao.cc/AttODao/AttOsHoYoDashboard/src/tag/${webTag}/Cargo.lock`);
 for(const link of await page.locator('.about-page a').all())assert.ok((await link.boundingBox()).height>=48,'about links keep a 48px target');
 await page.screenshot({path:path.join(root,'target/ui-about-desktop-dark.png'),fullPage:true});
 await openMenu();await page.locator('#ahd-menu').getByRole('combobox',{name:'Theme',exact:true}).selectOption('light');
 await page.waitForFunction(()=>document.documentElement.dataset.theme==='light');
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});await page.locator('#ahd-menu').evaluate(async element=>{await Promise.all(element.getAnimations().map(animation=>animation.finished.catch(()=>{})));});
 await page.screenshot({path:path.join(root,'target/ui-about-desktop-light.png'),fullPage:true});
 await page.setViewportSize({width:390,height:844});
 assert.ok(await page.locator('.about-facts a').last().evaluate(link=>{const r=link.getBoundingClientRect();return r.right<=link.closest('.panel').getBoundingClientRect().right;}),'repository link stays inside its panel');
 assert.ok(await page.locator('main.container').evaluate(e=>e.scrollWidth<=e.clientWidth),'about fits a narrow screen');
 await page.screenshot({path:path.join(root,'target/ui-about-mobile-light.png'),fullPage:true});
 await page.setViewportSize({width:1280,height:900});
 await openMenu();await page.locator('#ahd-menu').getByRole('combobox',{name:'Theme',exact:true}).selectOption('dark');
 await page.waitForFunction(()=>document.documentElement.dataset.theme==='dark'&&localStorage.getItem('ahd-theme')==='dark');
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});await page.locator('#ahd-menu').evaluate(async element=>{await Promise.all(element.getAnimations().map(animation=>animation.finished.catch(()=>{})));});
 await page.locator('.wordmark').click();await dashboard();
 // A reload opens the menu while slow game status is still loading; only the page data waits.
 let releaseStatus,heldStatus=0,passedStatus=0;const statusHeld=new Promise(resolve=>releaseStatus=resolve);
 const slowStatus=url=>/^\/api\/v1\/game-accounts\/[^/]+\/status$/.test(url.pathname);
 await page.route(slowStatus,async route=>{heldStatus++;await statusHeld;await route.fallback();passedStatus++;});
 await page.reload();
 for(let i=0;i<200&&heldStatus===0;i++)await page.waitForTimeout(50);
 assert.ok(heldStatus>0,'game status is requested and held');
 await page.waitForFunction(()=>document.getElementById('ahd-menu-trigger')?.matches(':enabled')&&document.querySelector('fieldset.app-shell')?.disabled===false,null,{timeout:3000});
 assert.equal(passedStatus,0,'game status is still pending');
 await openMenu();await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});
 releaseStatus();while(passedStatus<heldStatus)await page.waitForTimeout(50);
 await page.unroute(slowStatus);await page.locator('.resource strong').first().waitFor();await dashboard();
 // The menu opens on every press. Returning to a hidden tab used to start the dashboard refresh
 // with `spawn` from a raw browser listener, outside every Dioxus scope: that panic aborted the
 // Wasm UI, so the menu button (and everything else) silently stopped responding.
 const trigger=page.locator('#ahd-menu-trigger');
 const settled=()=>page.locator('#ahd-menu').evaluate(async element=>{await Promise.all(element.getAnimations().map(animation=>animation.finished.catch(()=>{})));});
 const pressMenu=async label=>{stage='menu press: '+label;await openMenu();assert.equal(await trigger.getAttribute('aria-expanded'),'true',label);};
 const menuClosed=async label=>{await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});await settled();assert.equal(await trigger.getAttribute('aria-expanded'),'false',label+' resets the open state');};
 const returnToTab=()=>page.evaluate(()=>{Object.defineProperty(document,'hidden',{configurable:true,value:true});document.dispatchEvent(new Event('visibilitychange'));delete document.hidden;document.dispatchEvent(new Event('visibilitychange'));});
 let releaseReturn,heldReturn=0,passedReturn=0;const returnHeld=new Promise(resolve=>releaseReturn=resolve);
 await page.route(slowStatus,async route=>{heldReturn++;await returnHeld;await route.fallback();passedReturn++;});
 await returnToTab();
 for(let i=0;i<200&&heldReturn===0;i++)await page.waitForTimeout(50);
 assert.deepEqual(errors,[],'returning to the tab does not abort the UI');
 assert.ok(heldReturn>0,'returning to the tab refreshes the game status when no refresh ran in the last minute (none since the reload)');
 for(const round of [1,2]){await pressMenu('during the held refresh #'+round);await page.keyboard.press('Escape');await menuClosed('Escape during the held refresh');}
 releaseReturn();while(passedReturn<heldReturn)await page.waitForTimeout(50);
 await page.unroute(slowStatus);await idle();
 const closeWith=[['the close button',()=>page.locator('#ahd-menu .drawer-heading button').click()],['Escape',()=>page.keyboard.press('Escape')],['the backdrop',()=>page.mouse.click(10,100)]];
 for(const round of [1,2])for(const [how,close] of closeWith){await pressMenu(`after ${how} #${round}`);await close();await menuClosed(how);}
 await menu('About');await page.waitForURL(origin+'/about');
 await pressMenu('after navigating from the menu');await page.keyboard.press('Escape');await menuClosed('Escape on About');
 await page.locator('.wordmark').click();await dashboard();
 await menu('Settings');await page.waitForURL(origin+'/settings/games');
 await returnToTab();await page.waitForTimeout(200);
 assert.deepEqual(errors,[],'returning to the tab on another page does not abort the UI');
 await pressMenu('after returning to the tab on Settings');await page.keyboard.press('Escape');await menuClosed('Escape on Settings');
 await page.goBack();await dashboard();
 await pressMenu('after browser Back');await page.keyboard.press('Escape');await menuClosed('Escape after Back');
 // A dialog that cannot be shown hands its state back instead of leaving the button dead.
 await page.evaluate(()=>{const original=HTMLDialogElement.prototype.showModal;HTMLDialogElement.prototype.showModal=function(){HTMLDialogElement.prototype.showModal=original;throw new DOMException('synthetic failure','InvalidStateError');};});
 await trigger.click();await page.waitForTimeout(300);
 assert.equal(await page.locator('#ahd-menu[open]').count(),0,'the failed dialog stays closed');
 assert.equal(await trigger.getAttribute('aria-expanded'),'false','a dialog that could not open does not stay marked open');
 await pressMenu('after a dialog failed to open');await page.keyboard.press('Escape');await menuClosed('Escape after the retry');
 stage='dashboard';
 // At 360px the selected game's details still close its card, below the login bonus.
 await page.setViewportSize({width:360,height:800});
 await page.waitForFunction(()=>document.getElementById('game-panel-genshin')?.getAttribute('role')==='tabpanel');
 assert.deepEqual(await detailsLast(),[true,true],'fetch details stay last on a narrow screen');
 const narrowDetails=genshin.locator('details.status-details');
 await narrowDetails.scrollIntoViewIfNeeded();
 const [narrowBonus,narrowSummary,narrowCard]=[await genshin.locator('.bonus-section').boundingBox(),await narrowDetails.locator('summary').boundingBox(),await genshin.boundingBox()];
 assert.ok(narrowSummary.y>=narrowBonus.y+narrowBonus.height&&narrowSummary.height>=48&&narrowSummary.x+narrowSummary.width<=narrowCard.x+narrowCard.width,'the details summary sits below the bonus inside the card with a 48px target');
 await narrowDetails.locator('summary').focus();await page.keyboard.press('Enter');
 await genshin.locator('.status-metadata').waitFor();
 await page.screenshot({path:path.join(root,'target/ui-dashboard-details-360.png'),fullPage:true});
 await page.keyboard.press('Enter');await genshin.locator('.status-metadata').waitFor({state:'hidden'});
 // Mobile ARIA tabs: hidden panel, roving focus and keyboard edges.
 await page.setViewportSize({width:390,height:844});
 await page.waitForFunction(()=>document.getElementById('game-panel-genshin')?.getAttribute('role')==='tabpanel');
 for(const [game,name] of [['genshin','Genshin Impact'],['starrail','Honkai: Star Rail']]){
  assert.equal(await page.locator(`#game-tab-${game} svg.game-mark[aria-hidden=true]`).count(),1,'each tab carries its game mark');
  assert.equal((await page.locator(`#game-tab-${game}`).innerText()).trim(),name);
 }
 assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=document.documentElement.clientWidth),'the tabs with marks do not widen a narrow page');
 assert.ok(await brandIcon.isVisible());
 assert.ok(await page.locator('.topbar-inner').evaluate(e=>e.scrollWidth<=e.clientWidth),'mobile header fits with icon');
 assert.ok(await genshin.isVisible());assert.ok(await starrail.isHidden());
 await page.locator('#ahd-menu').evaluate(async element=>{await Promise.all(element.getAnimations().map(animation=>animation.finished.catch(()=>{})));});
 await page.screenshot({path:path.join(root,'target/ui-dashboard-mobile.png'),fullPage:true});
 await page.locator('#game-tab-genshin').focus();await page.keyboard.press('ArrowRight');
 await starrail.waitFor();assert.ok(await genshin.isHidden());
 assert.equal(await page.locator('#game-tab-starrail').getAttribute('aria-selected'),'true');
 assert.equal(await page.locator('#game-tab-starrail').getAttribute('aria-controls'),'game-panel-starrail');
 assert.equal(await starrail.getAttribute('aria-labelledby'),'game-tab-starrail');
 assert.equal(await page.locator('#game-tab-genshin').getAttribute('tabindex'),'-1');
 assert.ok(await page.locator('#game-tab-starrail').evaluate(e=>e===document.activeElement));
 await page.keyboard.press('Home');await genshin.waitFor();
 await page.keyboard.press('End');await starrail.waitFor();
 // Touch swipes on the panels switch tabs like a tap: left = next, right = previous, no wrap.
 const touch=await context.newCDPSession(page);await touch.send('Emulation.setTouchEmulationEnabled',{enabled:true,maxTouchPoints:5});
 const drag=async(from,to,steps=6)=>{
  await touch.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[{x:from.x,y:from.y}]});
  for(let i=1;i<=steps;i++){await page.waitForTimeout(16);await touch.send('Input.dispatchTouchEvent',{type:'touchMove',touchPoints:[{x:from.x+(to.x-from.x)*i/steps,y:from.y+(to.y-from.y)*i/steps}]});}
  await touch.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]});await page.waitForTimeout(100);
  // The pager settles from the released position (a real transition in --normal-motion).
  await page.waitForFunction(()=>document.getElementById('game-panels')?.dataset.swipeDrag===undefined);
 };
 const titleAt=async game=>{const box=await page.locator(`#game-title-${game}`).boundingBox();return box.y+box.height/2;};
 const selectedGame=()=>page.locator('.game-tabs [aria-selected=true]').getAttribute('id');
 let y=await titleAt('starrail');
 await drag({x:100,y},{x:260,y});await genshin.waitFor();assert.ok(await starrail.isHidden());
 assert.equal(await selectedGame(),'game-tab-genshin','a right swipe selects the previous tab');
 y=await titleAt('genshin');
 await drag({x:100,y},{x:260,y});assert.equal(await selectedGame(),'game-tab-genshin','the first tab stays at the start');
 await drag({x:300,y},{x:140,y});await starrail.waitFor();assert.ok(await genshin.isHidden());
 assert.equal(await selectedGame(),'game-tab-starrail','a left swipe selects the next tab');
 await drag({x:300,y},{x:140,y});assert.equal(await selectedGame(),'game-tab-starrail','the last tab stays at the end');
 // A tap on the tab bar still works after swipes.
 await page.locator('#game-tab-genshin').click();await genshin.waitFor();
 // After a touch tap the tapped tab keeps :hover; a swipe that selects the other tab must not
 // leave two tabs looking selected (the shared button hover border is not the selected underline).
 const touchTap=async(session,locator)=>{await locator.scrollIntoViewIfNeeded();const box=await locator.boundingBox();const point={x:box.x+box.width/2,y:box.y+box.height/2};await session.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[point]});await session.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]});return point;};
 const tapped=await touchTap(touch,page.locator('#game-tab-starrail'));await starrail.waitFor();
 await oneTabLooksSelected('.game-tabs','game-tab-starrail','a tapped game tab is the only one that looks selected');
 y=await titleAt('starrail');await drag({x:100,y},{x:260,y});await genshin.waitFor();
 // A phone keeps :hover on the tapped tab; restore it if the emulation dropped it when the panel changed.
 if(!(await tabSelection('.game-tabs')).hovered.includes('game-tab-starrail'))await page.mouse.move(tapped.x,tapped.y);
 assert.deepEqual((await tabSelection('.game-tabs')).hovered,['game-tab-starrail'],'the tapped game tab still hovers');
 await oneTabLooksSelected('.game-tabs','game-tab-genshin','after tap then swipe one game tab looks selected');
 y=await titleAt('genshin');await drag({x:300,y},{x:140,y});await starrail.waitFor();
 await oneTabLooksSelected('.game-tabs','game-tab-starrail','swiping back onto the hovered game tab');
 await page.locator('#game-tab-starrail').focus();await page.keyboard.press('ArrowLeft');await genshin.waitFor();
 await oneTabLooksSelected('.game-tabs','game-tab-genshin','arrow keys after a swipe');
 assert.deepEqual(errors,[],'tapping and swiping game tabs raises no browser errors');
 // Pager: while the finger is down the selected panel follows it and the neighbour sits beside
 // it with its real content (inert, hidden from assistive technology); the tab bar and URL
 // change only once the swipe completes. Releases settle from the released position.
 const pagerWrites=[];page.on('request',request=>{if(request.url().includes('/api/v1/')&&request.method()!=='GET')pagerWrites.push(request.method()+' '+new URL(request.url()).pathname);});
 const hold=async(session,from,dx,dy=0,steps=6)=>{await session.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[from]});for(let i=1;i<=steps;i++){await page.waitForTimeout(16);await session.send('Input.dispatchTouchEvent',{type:'touchMove',touchPoints:[{x:from.x+dx*i/steps,y:from.y+dy*i/steps}]});}};
 const lift=(session,type='touchEnd')=>session.send('Input.dispatchTouchEvent',{type,touchPoints:[]});
 const pagerState=area=>page.evaluate(area=>{
  const a=document.getElementById(area),shift=e=>{const t=getComputedStyle(e).transform;return t==='none'?0:new DOMMatrixReadOnly(t).m41;};
  const lead=a.querySelector(':scope>[data-swipe-role=lead]'),peek=a.querySelector(':scope>[data-swipe-role=peek]'),ids=[...document.querySelectorAll('[id]')].map(e=>e.id);
  const focusable=e=>{const control=e.querySelector('button,a[href],input,select,textarea,[tabindex]');if(!control)return false;control.focus();const focused=document.activeElement===control;if(focused)control.blur();return focused;};
  return {drag:a.dataset.swipeDrag??null,width:a.clientWidth,scrollY,duplicateIds:ids.filter((id,i)=>ids.indexOf(id)!==i),
   lead:lead&&{page:lead.dataset.swipePage,x:shift(lead),left:lead.getBoundingClientRect().left,top:lead.getBoundingClientRect().top},
   peek:peek&&{page:peek.dataset.swipePage,id:peek.id,x:shift(peek),left:peek.getBoundingClientRect().left,visible:getComputedStyle(peek).display!=='none'&&peek.getBoundingClientRect().height>0,inert:peek.inert,hidden:peek.getAttribute('aria-hidden'),text:peek.innerText.trim().length,focusable:focusable(peek)}};
 },area);
 const dragging=(area,x)=>page.waitForFunction(({area,x})=>{const lead=document.querySelector(`#${area}>[data-swipe-role=lead]`);if(!lead)return false;const t=getComputedStyle(lead).transform;return t!=='none'&&Math.abs(new DOMMatrixReadOnly(t).m41-x)<1.5;},{area,x});
 const pagerAtRest=area=>page.waitForFunction(area=>{const a=document.getElementById(area);return a.dataset.swipeDrag===undefined&&!a.querySelector('[data-swipe-role]')&&[...a.children].every(e=>!e.style.transform&&!e.style.transition&&!e.style.length);},area);
 const shoot=async name=>{for(const theme of ['dark','light']){await page.evaluate(theme=>{document.documentElement.dataset.pagerShotTheme=document.documentElement.dataset.theme;document.documentElement.dataset.theme=theme;},theme);await page.screenshot({path:path.join(root,`target/ui-pager-${name}-${theme}.png`)});await page.evaluate(()=>{document.documentElement.dataset.theme=document.documentElement.dataset.pagerShotTheme;delete document.documentElement.dataset.pagerShotTheme;});}};
 for(const width of [360,412]){
  await page.setViewportSize({width,height:800});await genshin.waitFor();await page.evaluate(()=>scrollTo(0,0));
  const url=page.url(),from={x:Math.round(width/2),y:await titleAt('genshin')},before=await genshin.boundingBox();
  await hold(touch,from,-120);await dragging('game-panels',-120);
  let mid=await pagerState('game-panels');
  assert.equal(mid.drag,'','the pager marks the drag');
  assert.ok(mid.peek&&mid.peek.page==='1'&&mid.peek.visible&&mid.peek.text>0,`mid-drag the next game is visible with content: ${JSON.stringify(mid)}`);
  assert.ok(Math.abs(mid.peek.left-mid.lead.left-(mid.width+16))<1.5,`the neighbour sits beside the panel: ${JSON.stringify(mid)}`);
  assert.ok(mid.peek.inert&&mid.peek.hidden==='true'&&!mid.peek.focusable,'the neighbour is an inert preview');
  assert.ok(Math.abs(mid.lead.top-before.y)<1&&mid.scrollY===0,'the drag does not shift the page vertically');
  assert.deepEqual(mid.duplicateIds,[],'no duplicate ids mid-drag');
  assert.equal(await selectedGame(),'game-tab-genshin','the tab bar does not react mid-drag');assert.equal(page.url(),url);
  if(width===360)await shoot('games-360');
  await lift(touch);await page.locator('#game-tab-starrail[aria-selected=true]').waitFor();await pagerAtRest('game-panels');
  await starrail.waitFor();assert.ok(await genshin.isHidden());assert.equal(await starrail.evaluate(e=>e.inert||e.hasAttribute('aria-hidden')),false,'the new panel is interactive');
  await oneTabLooksSelected('.game-tabs','game-tab-starrail','a completed pager swipe leaves one tab looking selected');
  // The last tab resists and returns; a short slow drag and a cancelled touch snap back.
  const end={x:Math.round(width/2),y:await titleAt('starrail')};
  await hold(touch,end,-200);await page.waitForFunction(()=>document.querySelector('#game-panels>[data-swipe-role=lead]'));await page.waitForTimeout(50);
  mid=await pagerState('game-panels');
  assert.ok(mid.lead.x<0&&mid.lead.x>-56&&!mid.peek,`the last tab resists without a neighbour: ${JSON.stringify(mid)}`);
  await lift(touch);await pagerAtRest('game-panels');assert.equal(await selectedGame(),'game-tab-starrail','the last tab stays');
  await hold(touch,end,30,0,8);await dragging('game-panels',30);
  mid=await pagerState('game-panels');assert.ok(mid.peek&&mid.peek.page==='0'&&mid.peek.visible,'a short drag shows the previous game');
  await lift(touch);await pagerAtRest('game-panels');assert.equal(await selectedGame(),'game-tab-starrail','a short drag snaps back');
  await hold(touch,end,120);await dragging('game-panels',120);await lift(touch,'touchCancel');await pagerAtRest('game-panels');
  assert.equal(await selectedGame(),'game-tab-starrail','a cancelled touch snaps back');assert.ok(await genshin.isHidden());
  // A tab tapped right after a completed swipe (while the panels still move) is not
  // swallowed and wins over the swipe.
  await hold(touch,end,120);await dragging('game-panels',120);await lift(touch);
  await touchTap(touch,page.locator('#game-tab-starrail'));await pagerAtRest('game-panels');
  await page.locator('#game-tab-starrail[aria-selected=true]').waitFor({timeout:3000});await starrail.waitFor();assert.ok(await genshin.isHidden(),'the tapped tab wins over the settling swipe');
  await oneTabLooksSelected('.game-tabs','game-tab-starrail','a tab tapped during the settle');
  // A vertical drag scrolls natively and never moves the pager.
  await hold(touch,{x:Math.round(width/2),y:600},6,-200,8);
  assert.equal(await page.locator('#game-panels').evaluate(a=>a.dataset.swipeDrag??null),null,'a vertical drag never moves the pager');
  await lift(touch);await page.evaluate(()=>scrollTo(0,0));
  await hold(touch,{x:Math.round(width/2),y:await titleAt('starrail')},120);await lift(touch);
  await page.locator('#game-tab-genshin[aria-selected=true]').waitFor();await pagerAtRest('game-panels');
  await oneTabLooksSelected('.game-tabs','game-tab-genshin','swiping back with the pager');
 }
 await page.setViewportSize({width:390,height:844});await genshin.waitFor();
 assert.deepEqual(pagerWrites,[],'pager drags send no writes');
 assert.deepEqual(errors,[],'pager drags on game tabs raise no browser errors');
 // Edge starts (system back gesture), slanted vertical drags and mouse drags never switch.
 y=await titleAt('genshin');
 await drag({x:10,y},{x:200,y});assert.equal(await selectedGame(),'game-tab-genshin','edge swipe is ignored');
 await drag({x:300,y},{x:240,y:y+120});assert.equal(await selectedGame(),'game-tab-genshin','vertical drag is ignored');
 await page.mouse.move(300,y);await page.mouse.down();await page.mouse.move(100,y,{steps:6});await page.mouse.up();
 assert.equal(await selectedGame(),'game-tab-genshin','mouse drag is ignored');
 // A vertical swipe scrolls the page natively and keeps the tab.
 if(await page.evaluate(()=>document.documentElement.scrollHeight>innerHeight+200)){
  await page.evaluate(()=>scrollTo(0,0));
  await drag({x:200,y:700},{x:210,y:300},10);
  assert.ok(await page.evaluate(()=>scrollY>0),'a vertical touch drag scrolls the dashboard');
  assert.equal(await selectedGame(),'game-tab-genshin');
  await page.evaluate(()=>scrollTo(0,0));
 }
 // Form controls and horizontally scrolling content keep their own drags.
 const uidPicker=genshin.locator('select').first();
 if(await uidPicker.count()){const box=await uidPicker.boundingBox();const py=box.y+box.height/2;await drag({x:box.x+box.width-30,y:py},{x:box.x+30,y:py});assert.equal(await selectedGame(),'game-tab-genshin','a swipe on the UID picker is ignored');}
 await genshin.evaluate(panel=>{const strip=document.createElement('div');strip.id='swipe-probe';strip.style.cssText='overflow-x:auto;white-space:nowrap;height:48px';strip.textContent='x'.repeat(400);panel.prepend(strip);});
 const probe=await page.locator('#swipe-probe').boundingBox();
 await drag({x:300,y:probe.y+24},{x:120,y:probe.y+24});assert.equal(await selectedGame(),'game-tab-genshin','a swipe inside a horizontal scroller is ignored');
 assert.ok(await page.locator('#swipe-probe').evaluate(e=>e.scrollLeft>0),'a horizontal scroller still pans inside the pager (touch-action)');
 await page.locator('#swipe-probe').evaluate(e=>e.remove());
 // Wide screens show both games and do not swipe.
 await page.setViewportSize({width:1280,height:900});await page.waitForFunction(()=>document.getElementById('game-panels')?.dataset.swipeEnabled==='false');
 y=await titleAt('genshin');await drag({x:600,y},{x:300,y});
 await page.setViewportSize({width:390,height:844});await genshin.waitFor();
 assert.equal(await selectedGame(),'game-tab-genshin','no swipe while both games are shown');
 await touch.send('Emulation.setTouchEmulationEnabled',{enabled:false});await touch.detach();
 await page.setViewportSize({width:1280,height:900});
 // Pathname navigation supports back/forward and reload without bypassing auth gates.
 await menu('Settings');
 await page.locator('#settings-tab-security').click();await idle();
 await page.goBack();await page.locator('#settings-tab-uids[aria-selected=true]').waitFor();await idle();
 await page.goForward();await page.locator('#settings-tab-security[aria-selected=true]').waitFor();await idle();
 await page.reload();await page.locator('#settings-tab-security[aria-selected=true]').waitFor();await idle();
 // Every settings tab survives a reload, including notifications.
 await page.locator('#settings-tab-notifications').click();await idle();
 await page.waitForURL(origin+'/settings/notifications');
 await page.reload();await page.locator('#settings-tab-notifications[aria-selected=true]').waitFor();await idle();
 await page.locator('#webhook-url').waitFor();
 assert.equal(await page.title(),'Notifications – AHD','the notifications tab names the page');
 for(const id of ['#webhook-url','#resin-warn'])assert.ok((await page.locator(id).boundingBox()).height>=48,id+' uses the 48px text field');
 // The web lists only the Webhook's choices and leaves the app's (app_events) untouched.
 assert.equal(await page.locator('#app-event-signed_in, .event-matrix').count(),0);
 assert.ok(await page.locator('.event-list label.check').evaluateAll(rows=>rows.length===13&&rows.every(row=>row.querySelectorAll('svg[aria-hidden=true]').length===1&&row.querySelector('span').textContent.length>0)),'every notice kind has an icon beside its name');
 await page.locator('#event-reward_failed').check();
 assert.ok(await page.locator('#event-code_summary').isChecked(),'a row is on when either of its kinds is on');
 assert.ok(await page.locator('#event-code_action').isChecked());
 const saves=notificationSaves.length;
 // The settings grid at 1280px: the choices across the row, reminders and the Webhook side by
 // side in two columns, and one Save for all of them below.
 const notificationGrid=await page.locator('#settings-panel > .settings-grid').evaluate(grid=>{
  const cards=[...grid.querySelectorAll(':scope > section.panel')].map(card=>card.getBoundingClientRect());
  return {columns:getComputedStyle(grid).gridTemplateColumns.split(' ').length,cards:cards.length,wide:Math.round(cards[0].width)===Math.round(grid.getBoundingClientRect().width),pair:Math.abs(cards[1].top-cards[2].top)<1&&cards[2].left>cards[1].right};
 });
 assert.deepEqual(notificationGrid,{columns:2,cards:3,wide:true,pair:true});
 assert.equal(await page.locator('#settings-panel .field-hint:not(#webhook-url-hint)').count(),0,'only the Webhook URL keeps its data-loss line');
 // Reminders use the shared Hour/Minute select picker and show the server timezone.
 assert.equal(await page.locator('#daily-reminder-hour option').count(),24);
 assert.equal(await page.locator('#daily-reminder-minute option').count(),60);
 assert.equal(await page.locator('#weekly-reminder-hour option').count(),24);
 assert.equal(await page.locator('#weekly-reminder-minute option').count(),60);
 await page.locator('#daily-reminder-timezone').waitFor();
 // Invalid resin warning hours are blocked client-side with aria-invalid, field error, and focus.
 await page.locator('#resin-warn').fill('0');
 await page.locator('.settings-actions button').first().click();
 assert.equal(notificationSaves.length,saves,'invalid reminder values are not sent');
 assert.equal(await page.locator('#resin-warn').getAttribute('aria-invalid'),'true');
 await page.locator('#resin-warn-error').waitFor();
 assert.equal(await page.evaluate(()=>document.activeElement?.id),'resin-warn','focus moves to the first invalid reminder field');
 await page.locator('#resin-warn').fill('2');
 await page.locator('#daily-reminder-hour').selectOption('09');
 await page.locator('#daily-reminder-minute').selectOption('05');
 assert.equal(await page.locator('#settings-panel .field-error').count(),0,'editing invalid fields clears their errors');
 await page.locator('.settings-actions button').first().click();
 await page.locator('.status.success').waitFor();
 assert.equal(notificationSaves.length,saves+1);
 await page.waitForFunction(()=>document.activeElement?.matches('.settings-actions button:first-child'),null,{timeout:3000});
 const saved=notificationSaves.at(-1);
 assert.equal(saved.daily_reminder_time,'09:05');
 assert.equal(saved.events.reward_failed,true);
 assert.equal(saved.events.code_redeemed,true);assert.equal(saved.events.code_action_required,true);
 // The code summary row switches both per-run summaries (new codes and results) together.
 await page.locator('#event-code_summary').uncheck();
 await page.locator('.settings-actions button').first().click();await idle();
 assert.equal(notificationSaves.length,saves+2);
 assert.deepEqual([notificationSaves.at(-1).events.code_available,notificationSaves.at(-1).events.code_redeemed],[false,false]);
 assert.ok(!('app_events' in saved),'the web keeps the app choices');
 assert.ok(!('webhook_url' in saved),'an empty URL field keeps the stored URL');
 // Removing a webhook asks for confirmation and sends stored values instead of dirty edits.
 webhookConfigured=true;
 await page.locator('#settings-tab-uids').click();await page.locator('#settings-tab-notifications').click();await idle();
 await page.locator('#resin-warn').fill('0');
 const beforeRemove=notificationSaves.length;
 await button('Remove webhook').click();
 const webhookDialog=page.locator('#remove-webhook-dialog');
 await webhookDialog.waitFor();
 assert.deepEqual(await webhookDialog.locator('.actions button').allInnerTexts(),['Cancel','Remove webhook']);
 await webhookDialog.getByRole('button',{name:'Cancel',exact:true}).click();
 await webhookDialog.waitFor({state:'detached'});
 assert.equal(notificationSaves.length,beforeRemove,'cancelling webhook removal sends nothing');
 await button('Remove webhook').click();await webhookDialog.waitFor();
 await webhookDialog.getByRole('button',{name:'Remove webhook',exact:true}).click();await idle();
 assert.equal(notificationSaves.length,beforeRemove+1);
 assert.equal(notificationSaves.at(-1).webhook_url,null);
 assert.equal(notificationSaves.at(-1).resin_warn_hours,2,'webhook removal sends stored values, not dirty edits');
 webhookConfigured=false;
 // Redemption codes: a mode per UID, the last result, summary chips, entry validation,
 // history with the official link for notify-only codes, redeem now and the action-required state.
 await settings('codes');
 await page.waitForURL(origin+'/settings/codes');
 await page.locator('#code-mode-'+uid(5)).waitFor();
 assert.equal(await page.title(),'Codes – AHD','the codes tab names the page');
 assert.equal(await page.locator('#settings-panel').getAttribute('aria-labelledby'),'settings-tab-codes');
 assert.deepEqual(await page.locator('#settings-panel select[id^=code-mode-]').evaluateAll(selects=>selects.map(select=>[select.id.slice(-2),select.value])),[['05','auto'],['06','notify'],['08','off']]);
 assert.equal(await page.locator('#codes-cookie-notice, #codes-action').count(),0,'no notice while redemption works');
 const enText=JSON.parse(fs.readFileSync(path.join(root,'dashboard-ui/locales/en.json'),'utf8'));
 assert.ok((await page.locator('.catalogue-line').innerText()).includes('Code list fetched '+enText['time.hours_ago'].replace('{count}','1')),'the list status names the last fetch');
 assert.equal((await page.locator('#code-last-'+uid(5)).innerText()).replace(/\s+/g,' ').trim().split(' · ')[0],'Last result: Redeemed');
 // Chips: a symbol with its count; the sentence is the accessible name. Zero counts stay hidden.
 const genshinChips=page.locator('.reward-card.genshin .summary-chips .status-mark');
 assert.deepEqual(await genshinChips.evaluateAll(marks=>marks.map(mark=>[mark.dataset.status,mark.querySelector('.status-short').textContent])),[['done','1'],['open','1'],['waiting','1']]);
 assert.equal(await page.locator('.reward-card.starrail .summary-chips').count(),0,'a quiet game shows no chips');
 // The history folds behind its title and row count (closed by default, remembered on the
 // device); the list status keeps its (?) help with the source and the modes.
 const codesFold=page.locator('details.fold[data-section="settings/codes/history"]');
 assert.equal(await codesFold.evaluate(e=>e.open),false,'the redemption history starts closed');
 assert.equal(await codesFold.locator('summary .fold-title').innerText(),enText['codes.history_title']);
 assert.equal(await codesFold.locator('summary .fold-count').innerText(),'(4)','the header counts the rows');
 assert.ok(await page.locator('#codes-refresh').isHidden(),'the history tools wait inside the fold');
 assert.equal(await page.locator('.codes-page .hint-fold, #auto-needs-cookie').count(),0,'no folded explanation and no hint paragraph');
 const codesHelp=page.locator('#codes-about-button');
 assert.equal(await codesHelp.getAttribute('aria-label'),'Help: '+enText['codes.about_title']);
 await codesHelp.click();
 assert.ok((await page.locator('#codes-about-tip').innerText()).includes(enText['codes.about_source']),'the help names the source');
 await page.keyboard.press('Escape');await page.locator('#codes-about-tip').waitFor({state:'detached'});
 await codesFold.locator('summary').click();await page.locator('#codes-refresh').waitFor();
 assert.equal(await page.evaluate(()=>localStorage.getItem('ahd-section:settings/codes/history')),'open','the open history is remembered');
 // History: code, reward text, result word and time; the official link only for notify-only codes.
 const historyRows=page.locator('.codes-history > li');
 assert.equal(await historyRows.count(),4);
 assert.ok(await historyRows.evaluateAll(rows=>rows.every(row=>{const mark=row.querySelector('.run-state > .status-mark');return mark&&mark.dataset.status&&mark.textContent.trim().length>0&&row.querySelector('.code-text').textContent.length>0&&row.querySelector('time[datetime]');})),'every row has a result word, a code and a time');
 assert.ok((await historyRows.first().innerText()).includes('Primogem ×60 · Mora ×10000'),'reward text is readable');
 const official=page.locator('.codes-history a.external-link');
 assert.equal(await official.count(),1,'only the notify-only code links to the official site');
 assert.deepEqual(await official.evaluate(a=>[a.getAttribute('href'),a.target,a.rel]),['https://genshin.hoyoverse.com/en/gift?code=GENSHINGIFT','_blank','noopener noreferrer']);
 assert.ok((await page.locator('.codes-history').innerText()).includes(enText['codes.reason_invalid_manual']));
 // HoYoLAB's numbers stay in the server log and metrics: no row shows one (text, tooltip or
 // accessible name), and removing it leaves no empty separator.
 const retcodes=['-2003','-1071','-1073','-3101'];
 // Class names are not shown and carry build hashes (dx-button-149e8bc4), so only text and other
 // attributes are searched for HoYoLAB's numbers.
 const numberFree=locator=>locator.evaluateAll((elements,codes)=>elements.flatMap(element=>[element,...element.querySelectorAll('*')]).flatMap(node=>[node.textContent,...[...node.attributes].filter(attribute=>attribute.name!=='class').map(attribute=>attribute.value)]).filter(value=>/-\d{3,}/.test(value)||codes.some(code=>value.includes(code))),retcodes);
 const separatorsClean=()=>page.locator('.codes-history .run-state').evaluateAll(lines=>lines.map(line=>line.textContent.replace(/\s+/g,' ').trim()).filter(text=>/·\s*·|·$|^·/.test(text)));
 assert.equal(await page.locator('.codes-history .retcode').count(),0);
 assert.deepEqual(await numberFree(historyRows),[],'no row shows HoYoLAB\'s number');
 assert.deepEqual(await separatorsClean(),[],'no empty separator is left in a row');
 // Changing a mode saves it at once.
 await page.locator('#code-mode-'+uid(8)).selectOption('notify');await page.locator('.status.success').getByText('Code mode saved.',{exact:true}).waitFor();await idle();
 assert.deepEqual(codePatches.at(-1),{id:uid(8),mode:'notify'});
 assert.equal(await page.locator('#code-mode-'+uid(8)).inputValue(),'notify');
 // Code entry at 1280px: the code field takes the free width with Redeem right after it; the
 // format rule shows only as the error; the redeem buttons share a row.
 assert.equal(await page.locator('#codes-manual-hint').count(),0,'no standing format line');
 assert.equal(await page.locator('#codes-manual-code').getAttribute('aria-describedby'),null);
 const entryLayout=await page.evaluate(()=>{const input=document.getElementById('codes-manual-code').getBoundingClientRect(),submit=document.getElementById('codes-manual-submit').getBoundingClientRect(),form=document.querySelector('.manual-form').getBoundingClientRect(),now=document.getElementById('codes-redeem-now').getBoundingClientRect(),bulk=document.getElementById('codes-bulk-open')?.getBoundingClientRect();return {wide:input.width>=form.width/3,adjacent:submit.left-input.right>=0&&submit.left-input.right<=24,end:Math.abs(submit.right-form.right)<2,row:!bulk||(Math.abs(bulk.top-now.top)<1&&bulk.left>now.right)};});
 assert.deepEqual(entryLayout,{wide:true,adjacent:true,end:true,row:true},'code entry layout');
 // Code entry: a malformed code is refused in the form; a valid one goes to all UIDs or one.
 const entries=codeEntries.length;
 await page.locator('#codes-manual-code').fill('BAD-CODE');await button('Redeem').click();
 await page.locator('#codes-manual-error').waitFor();
 assert.equal(await page.locator('#codes-manual-error').innerText(),enText['codes.manual_error_format'],'the error states the rule');
 assert.equal(codeEntries.length,entries,'a malformed code is never sent');
 assert.equal(await page.locator('#codes-manual-code').getAttribute('aria-invalid'),'true');
 assert.ok(await page.locator('#codes-manual-code').evaluate(e=>e===document.activeElement),'the field keeps focus to fix the code');
 assert.ok((await page.locator('#codes-manual-code').getAttribute('aria-describedby')).includes('codes-manual-error'));
 await page.locator('#codes-manual-code').fill('newgift77');await button('Redeem').click();
 await page.locator('.status.success').getByText('Code accepted. The result appears in the history.',{exact:true}).waitFor();await idle();
 assert.deepEqual(codeEntries.at(-1),{game_kind:'genshin',code:'NEWGIFT77'},'all UIDs by default, upper-cased');
 assert.equal(await page.locator('#codes-manual-code').inputValue(),'','an accepted code clears the field');
 assert.equal(await page.locator('#codes-manual-error').count(),0);
 await page.locator('#codes-manual-uid').selectOption(uid(6));await page.locator('#codes-manual-code').fill('ONEUID001');await button('Redeem').click();
 await page.locator('.status.success').getByText('Code accepted. The result appears in the history.',{exact:true}).waitFor();await idle();
 assert.deepEqual(codeEntries.at(-1),{game_kind:'genshin',code:'ONEUID001',game_account_id:uid(6)});
 assert.equal(await historyRows.count(),7,'entered codes appear as pending rows');
 // Redeem now.
 await page.locator('#codes-redeem-now').click();await page.locator('.status.success').getByText('Redemption started. Results appear in the history.',{exact:true}).waitFor();await idle();
 assert.equal(codeRuns,1);
 // A long history shows 20 rows at a time; the game filter starts again at 20.
 const extra=Array.from({length:25},(_,i)=>({game_account_id:uid(5),game_kind:'genshin',game_uid:'600000005',code_id:null,code:'OLDCODE'+String(i).padStart(3,'0'),source:'manual',state:'expired',updated_at:hoursAgo(100+i),next_attempt_at:null,redeem_url:null}));
 codeHistory.push(...extra);
 await page.locator('#codes-refresh').click();await idle();
 await page.locator('#codes-show-more').waitFor();
 assert.equal(await historyRows.count(),20);
 await page.locator('#codes-show-more').click();await page.locator('#codes-show-more').waitFor({state:'detached'});
 assert.equal(await historyRows.count(),32);
 await page.locator('#codes-history-game').selectOption('starrail');await page.locator('#codes-history-empty').waitFor();assert.equal(await historyRows.count(),0,'the filter keeps one game');
 await page.locator('#codes-history-game').selectOption('');assert.equal(await historyRows.count(),20,'changing the filter starts again at 20');
 codeHistory.splice(codeHistory.length-extra.length,extra.length);
 await page.locator('#codes-refresh').click();await idle();
 // Redeem all listed codes (UIDs outside auto): the dialog names each UID with its count,
 // all with codes preselected; deselecting one changes the total; confirming queues only the
 // chosen ones, leaves the modes alone and shows the summary; the history shows them pending.
 const bulkOpen=page.locator('#codes-bulk-open');
 assert.ok(await bulkOpen.isEnabled());
 assert.equal(await bulkOpen.innerText(),enText['codes.bulk_open']);
 assert.ok((await bulkOpen.boundingBox()).height>=44,'the button is a full-size target');
 const bulkShot=async name=>{for(const width of [1280,360]){await page.setViewportSize({width,height:width===360?800:900});await page.waitForTimeout(50);await page.screenshot({path:path.join(root,`target/ui-codes-bulk-${name}-${width}.png`),fullPage:name.includes('button')});}await page.setViewportSize({width:1280,height:900});};
 await bulkShot('button-en');
 await bulkOpen.click();await page.locator('#codes-bulk-dialog[open]').waitFor();
 const bulkDialog=page.locator('#codes-bulk-dialog');
 assert.equal(await bulkDialog.getAttribute('aria-labelledby'),'codes-bulk-dialog-title');
 assert.deepEqual(await bulkDialog.locator('input[type=checkbox]').evaluateAll(boxes=>boxes.map(box=>[box.id.slice(-2),box.checked,box.disabled])),[['06',true,false],['08',true,false]],'every UID outside auto with codes starts chosen');
 assert.ok((await bulkDialog.locator('.checkbox-row').evaluateAll(rows=>rows.map(row=>row.getBoundingClientRect().height))).every(height=>height>=48),'each UID row is a 48px target');
 const bulkText=(await bulkDialog.innerText()).replace(/\s+/g,' ');
 for(const key of ['codes.bulk_body','codes.bulk_pacing']) assert.ok(bulkText.includes(enText[key]),key);
 assert.ok(bulkText.includes('UID 600000006 · os_usa')&&bulkText.includes('2 codes · Notify only')&&bulkText.includes('1 code · Off'),bulkText);
 assert.equal(await page.locator('#codes-bulk-total').innerText(),'3 codes will be sent in total.');
 // Focus moves through the dialog (the native modal keeps the page behind it inert).
 for(let i=0;i<3;i++){await page.keyboard.press('Tab');assert.ok(await bulkDialog.evaluate(dialog=>dialog.contains(document.activeElement)),'focus stays in the dialog');}
 await page.setViewportSize({width:360,height:800});await page.waitForTimeout(50);
 assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),360,'no page overflow with the dialog at 360px');
 await page.screenshot({path:path.join(root,'target/ui-codes-bulk-dialog-en-360.png')});
 await auditLayout('codes-bulk-dialog-en-360');
 await captureVisual('codes-bulk-dialog-en-360',{fullPage:false});
 for(const width of [412,768]){await page.setViewportSize({width,height:900});await page.waitForTimeout(50);assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),width,'no page overflow with the dialog at '+width+'px');await auditLayout(`codes-bulk-dialog-en-${width}`);}
 await page.setViewportSize({width:1280,height:900});
 await auditLayout('codes-bulk-dialog-en-1280-dark');
 const enTheme=await page.evaluate(()=>{const before=document.documentElement.dataset.theme;document.documentElement.dataset.theme='light';return before;});
 await page.waitForTimeout(50);await page.screenshot({path:path.join(root,'target/ui-codes-bulk-dialog-en-1280-light.png')});
 await auditLayout('codes-bulk-dialog-en-1280-light');
 await captureVisual('codes-bulk-dialog-en-1280-light',{fullPage:false});
 await page.evaluate(theme=>{if(theme===undefined)delete document.documentElement.dataset.theme;else document.documentElement.dataset.theme=theme;},enTheme);
 // Escape closes it and focus goes back to the button; nothing is sent.
 await page.keyboard.press('Escape');await page.locator('#codes-bulk-dialog').waitFor({state:'detached'});
 assert.ok(await bulkOpen.evaluate(e=>e===document.activeElement),'focus returns to the button');
 assert.equal(codeListed.length,0);
 await bulkOpen.click();await page.locator('#codes-bulk-dialog[open]').waitFor();
 await page.locator('label[for=codes-bulk-'+uid(8)+']').click();
 assert.equal(await page.locator('#codes-bulk-'+uid(8)).isChecked(),false);
 assert.equal(await page.locator('#codes-bulk-total').innerText(),'2 codes will be sent in total.');
 await page.locator('label[for=codes-bulk-'+uid(6)+']').click();
 assert.equal(await page.locator('#codes-bulk-total').innerText(),enText['codes.bulk_choose']);
 assert.ok(await page.locator('#codes-bulk-confirm').isDisabled(),'nothing chosen, nothing to confirm');
 await page.locator('label[for=codes-bulk-'+uid(6)+']').click();
 const historyBefore=codeHistory.length,patchesBefore=codePatches.length;
 await page.locator('#codes-bulk-confirm').click();
 await page.locator('.status.success').getByText(enText['codes.bulk_accepted'],{exact:true}).waitFor();await idle();
 assert.deepEqual(codeListed.at(-1),{game_account_ids:[uid(6)]},'only the chosen UID is sent');
 assert.equal(codePatches.length,patchesBefore,'no mode changes');
 assert.equal(await page.locator('#codes-bulk-summary').innerText(),'2 codes are now pending. Left out: 1 with a result already.');
 assert.equal(await page.locator('#codes-bulk-summary').getAttribute('role'),'status');
 const queuedRows=historyRows.filter({has:page.locator('.code-text',{hasText:/^LISTED1\d$/})});
  assert.equal(await queuedRows.count(),2,'queued codes appear in the history');
 assert.deepEqual(await queuedRows.locator('.run-state > .status-mark').evaluateAll(marks=>marks.map(mark=>mark.dataset.status)),['waiting','waiting'],'queued codes read as pending');
 assert.ok((await page.locator('#codes-redeem-now').innerText()).includes('(3)'),'redeem now counts the queued codes');
 assert.deepEqual(errors,[],'the dialog raises no browser errors');
 // Disabled with a linked reason: nothing left, the administrator stopped it, no Cookie.
 codeRedemption={...codeRedemption,bulk:codeRedemption.bulk.map(c=>({...c,codes:0}))};
 await page.locator('#codes-refresh').click();await page.locator('#codes-bulk-hint').waitFor();await idle();
 const bulkReason=async key=>{assert.ok(await bulkOpen.isDisabled(),key);assert.equal(await bulkOpen.getAttribute('aria-describedby'),'codes-bulk-hint');assert.equal(await page.locator('#codes-bulk-hint').innerText(),enText[key]);};
 await bulkReason('codes.bulk_nothing');
 await bulkShot('button-disabled-en');
 codeRedemption={...codeRedemption,bulk:codeRedemption.bulk.map(c=>({...c,codes:1}))};
 Object.assign(codeCatalogue,{enabled:false});
 await page.locator('#codes-refresh').click();await idle();await bulkReason('codes.manual_blocked_admin');
 Object.assign(codeCatalogue,{enabled:true});
 codeRedemption={...codeRedemption,redemption_credentials:false};
 await page.locator('#codes-refresh').click();await page.locator('#codes-cookie-notice').waitFor();await idle();await bulkReason('codes.manual_blocked_cookie');
 codeRedemption={...codeRedemption,redemption_credentials:true};
 // Hidden when every UID is automatic.
 const bulkCandidates=codeRedemption.bulk;
 codeRedemption={...codeRedemption,bulk:[]};
 await page.locator('#codes-refresh').click();await page.locator('#codes-bulk-open').waitFor({state:'detached'});await idle();
 codeRedemption={...codeRedemption,bulk:bulkCandidates,pending:1};
 codeHistory.splice(0,codeHistory.length-historyBefore);
 await page.locator('#codes-refresh').click();await bulkOpen.waitFor();await idle();
 // Source status: before any successful fetch there is no "last success" to name and no
 // known code; afterwards one failure and several read differently in English.
 Object.assign(codeCatalogue,{last_success_at:null,consecutive_failures:1});
 await page.locator('#codes-refresh').click();await page.locator('.codes-page .warning-line').waitFor();await idle();
 let sourceLine=(await page.locator('.codes-page .warning-line').innerText()).replace(/\s+/g,' ').trim();
 assert.ok(sourceLine.startsWith('The code list has not been fetched yet (1 failed attempt).'),sourceLine);
 assert.ok(!/Not fetched|last success|known codes|failures/.test(sourceLine),sourceLine);
 Object.assign(codeCatalogue,{consecutive_failures:3});
 await page.locator('#codes-refresh').click();await page.locator('.codes-page .warning-line').filter({hasText:'3 failed attempts'}).waitFor();await idle();
 Object.assign(codeCatalogue,{consecutive_failures:0});
 await page.locator('#codes-refresh').click();await page.locator('.codes-page .warning-line').waitFor({state:'detached'});await idle();
 assert.equal((await page.locator('.catalogue-line').innerText()).replace(/\s+/g,' ').trim().split(' · ')[0],'Code list not fetched yet','before the first fetch the status says so');
 Object.assign(codeCatalogue,{last_success_at:hoursAgo(13),consecutive_failures:1});
 await page.locator('#codes-refresh').click();await page.locator('.codes-page .warning-line').filter({hasText:'The latest fetch of the code list failed'}).waitFor();await idle();
 sourceLine=(await page.locator('.codes-page .warning-line').innerText()).replace(/\s+/g,' ').trim();
 assert.ok(sourceLine.includes('(last success ')&&!sourceLine.includes('failures'),sourceLine);
 Object.assign(codeCatalogue,{consecutive_failures:4});
 await page.locator('#codes-refresh').click();await page.locator('.codes-page .warning-line').filter({hasText:'4 failures in a row, last success '}).waitFor();await idle();
 Object.assign(codeCatalogue,{last_success_at:hoursAgo(1),consecutive_failures:0});
 await page.locator('#codes-refresh').click();await page.locator('.codes-page .warning-line').waitFor({state:'detached'});await idle();
 // Chips at 360px: two chips stay on the game-name line; four chips wrap as one group
 // inside the card. "Needs" agrees with a count of one.
 const chipRows=[['redeemed',uid(8),'starrail','700000008'],['announced',uid(8),'starrail','700000008'],['unknown',uid(5),'genshin','600000005']].map(([state,id,game_kind,game_uid],i)=>({game_account_id:id,game_kind,game_uid,code_id:null,code:'CHIPCODE'+i,source:'manual',state,updated_at:hoursAgo(2),next_attempt_at:null,redeem_url:null}));
 codeHistory.push(...chipRows);
 await page.setViewportSize({width:360,height:800});
 await page.locator('#codes-refresh').click();await page.locator('.reward-card.starrail .summary-chips').waitFor();await idle();
 const chipBoxes=await page.evaluate(()=>Object.fromEntries([...document.querySelectorAll('.codes-page .reward-card')].map(card=>{
  const box=e=>{const b=e.getBoundingClientRect();return {top:b.top,bottom:b.bottom,left:b.left,right:b.right};};
  const chips=[...card.querySelectorAll('.summary-chips li')].map(box);
  return [['genshin','starrail'].find(game=>card.classList.contains(game)),{name:box(card.querySelector('.game-head h3')),list:box(card.querySelector('.summary-chips')),chips,card:box(card)}];
 })));
 const {starrail:twoChips,genshin:fourChips}=chipBoxes;
 assert.equal(twoChips.chips.length,2);
 assert.ok(twoChips.list.top<twoChips.name.bottom&&twoChips.list.bottom>twoChips.name.top&&twoChips.list.left>=twoChips.name.right,'two chips sit on the name line: '+JSON.stringify(twoChips));
 assert.ok(twoChips.list.right<=twoChips.card.right+0.5,'two chips stay inside the card');
 assert.equal(fourChips.chips.length,4);
 assert.equal(new Set(fourChips.chips.map(chip=>Math.round(chip.top))).size,1,'four chips never split across lines');
 assert.ok(fourChips.chips.every(chip=>chip.left>=fourChips.card.left-0.5&&chip.right<=fourChips.card.right+0.5),'four chips do not overflow the card: '+JSON.stringify(fourChips));
 assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth),360,'no page overflow at 360px');
 assert.equal(await page.locator('.reward-card.genshin .summary-chips .status-mark[data-status=warn]').getAttribute('title'),'1 needs checking or action (result unknown: last 7 days)');
 codeHistory.splice(codeHistory.length-chipRows.length,chipRows.length);
 await page.setViewportSize({width:1280,height:900});
 await page.locator('#codes-refresh').click();await idle();
 // Action required (CAPTCHA): the alert names the action; entry waits; Resume is the explicit retry.
 codeRedemption={...codeRedemption,action_required:'captcha_required',action_at:hoursAgo(1)};
 await page.locator('#codes-refresh').click();await page.locator('#codes-action').waitFor();await idle();
 assert.equal(await page.locator('#codes-action').getAttribute('role'),'alert');
 assert.ok((await page.locator('#codes-action').innerText()).includes('Action required'));
 assert.ok(await page.locator('#codes-manual-code').isDisabled(),'entry waits while an action is required');
 assert.ok(await page.locator('#codes-bulk-open').isDisabled(),'listed codes wait while an action is required');
 assert.equal(await page.locator('#codes-bulk-hint').innerText(),enText['codes.manual_blocked_action']);
 assert.equal((await page.locator('#code-last-'+uid(5)).innerText()).includes('Paused'),true,'automatic UIDs read as paused');
 await page.locator('#codes-resume').click();await page.locator('#codes-action').waitFor({state:'detached'});await idle();
 assert.equal(codeRuns,2);
 // A Cookie answer right after a Cookie update: the notice says registering it again will not
 // help, names HoYoLAB's number and leads to the steps.
 codeRedemption={...codeRedemption,action_required:'cookie_invalid',action_at:hoursAgo(0.01),action_retcode:-1071,cookie_verified_at:hoursAgo(0.05),action_after_cookie_update:true};
 await page.locator('#codes-refresh').click();await page.locator('#codes-action').waitFor();await idle();
 assert.equal(await page.locator('#codes-action').getAttribute('role'),'alert');
 assert.equal(await page.locator('#codes-action-retcode').count(),0,'the notice names no number');
 assert.deepEqual(await numberFree(page.locator('#codes-action')),[]);
 const repeatBody=await page.locator('#codes-action-body').innerText();
 assert.ok(repeatBody.includes('Registering the same Cookie again will not help')&&repeatBody.includes('cookie_token_v2'),repeatBody);
 codeRedemption={...codeRedemption,action_after_cookie_update:false};
 await page.locator('#codes-refresh').click();await idle();
 const usualBody=await page.locator('#codes-action-body').innerText();
 assert.ok(usualBody.includes('register the Cookie again')&&!usualBody.includes('will not help'),usualBody);
 // A UID HoYoLAB did not find waits on its own, with what reopens it (and no number).
 codeHistory.unshift({game_account_id:uid(5),game_kind:'genshin',game_uid:'600000005',code_id:null,code:'NOTFOUND01',source:'manual',state:'no_game_account',retcode:-1073,updated_at:hoursAgo(0),next_attempt_at:null,redeem_url:null});
 await page.locator('#codes-refresh').click();await idle();
 const notFound=page.locator('.codes-history > li',{hasText:'NOTFOUND01'});
 assert.equal(await notFound.locator('.run-state > .status-mark').getAttribute('data-status'),'warn');
 const notFoundText=(await notFound.innerText()).replace(/\s+/g,' ');
 assert.ok(notFoundText.includes('UID not found')&&!notFoundText.includes('1073')&&!notFoundText.includes('error')&&notFoundText.includes(enText['codes.reason_no_game_account']),notFoundText);
 assert.deepEqual(await numberFree(historyRows),[]);
 // In Japanese too: failed rows and both action notices carry the result words and the steps,
 // never HoYoLAB's number. Screenshots (ja, dark) at 1280px and 360px.
 const jaText=JSON.parse(fs.readFileSync(path.join(root,'dashboard-ui/locales/ja.json'),'utf8'));
 codeHistory.unshift({game_account_id:uid(8),game_kind:'starrail',game_uid:'700000008',code_id:null,code:'COOKIEFAIL1',source:'manual',state:'cookie_invalid',retcode:-1071,updated_at:hoursAgo(0),next_attempt_at:null,redeem_url:null});
 codeRedemption={...codeRedemption,action_after_cookie_update:true};
 await openMenu();await page.locator('#ahd-menu').getByRole('combobox',{name:'Language',exact:true}).selectOption('ja');
 await page.waitForFunction(()=>document.documentElement.lang==='ja');
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});
 await page.locator('#codes-refresh').click();await page.locator('.codes-history > li',{hasText:'COOKIEFAIL1'}).waitFor();await idle();
 const codesShot=async name=>{await page.evaluate(()=>{document.documentElement.dataset.codesShotTheme=document.documentElement.dataset.theme;document.documentElement.dataset.theme='dark';});for(const width of [1280,360]){await page.setViewportSize({width,height:width===360?800:900});await settled();await page.screenshot({path:path.join(root,`target/ui-codes-${name}-${width}-ja-dark.png`),fullPage:true});}await page.setViewportSize({width:1280,height:900});await page.evaluate(()=>{document.documentElement.dataset.theme=document.documentElement.dataset.codesShotTheme;delete document.documentElement.dataset.codesShotTheme;});};
 for(const [code,key] of [['COOKIEFAIL1','codes.result_cookie_invalid'],['NOTFOUND01','codes.result_no_game_account'],['TYPEDCODE1','codes.result_invalid']]){
  const text=(await page.locator('.codes-history > li',{hasText:code}).innerText()).replace(/\s+/g,' ');
  assert.ok(text.includes(jaText[key])&&!text.includes('エラー'),text);
 }
 assert.deepEqual(await numberFree(historyRows),[],'no Japanese row shows a number');
 assert.deepEqual(await separatorsClean(),[]);
 assert.ok((await page.locator('#codes-action').innerText()).includes(jaText['codes.action_cookie_title']));
 assert.ok((await page.locator('#codes-action-body').innerText()).includes('cookie_token_v2'));
 assert.equal(await page.locator('#codes-action-retcode').count(),0);
 assert.deepEqual(await numberFree(page.locator('#codes-action')),[],'the Japanese Cookie notice names no number');
 await codesShot('cookie');
 codeRedemption={...codeRedemption,action_required:'captcha_required',action_retcode:-3101,action_after_cookie_update:false};
 await page.locator('#codes-refresh').click();await page.locator('#codes-resume').waitFor();await idle();
 assert.ok((await page.locator('#codes-action').innerText()).includes(jaText['codes.action_captcha_title']));
 assert.equal(await page.locator('#codes-action-retcode').count(),0);
 assert.deepEqual(await numberFree(page.locator('#codes-action')),[],'the Japanese CAPTCHA notice names no number');
 await codesShot('captcha');
 // Japanese (dark): the button held by the action, then enabled, and the dialog at 1280px
 // and 360px.
 const jaTheme=await page.evaluate(()=>{const before=document.documentElement.dataset.theme;document.documentElement.dataset.theme='dark';return before;});
 assert.equal(await page.locator('#codes-bulk-hint').innerText(),jaText['codes.manual_blocked_action']);
 await bulkShot('button-disabled-ja');
 const jaAction=codeRedemption;
 codeRedemption={...codeRedemption,action_required:null,action_at:null,action_retcode:null};
 await page.locator('#codes-refresh').click();await page.locator('#codes-action').waitFor({state:'detached'});await idle();
 assert.equal(await page.locator('#codes-bulk-open').innerText(),jaText['codes.bulk_open']);
 await bulkShot('button-ja');
 await page.locator('#codes-bulk-open').click();await page.locator('#codes-bulk-dialog[open]').waitFor();
 assert.ok((await page.locator('#codes-bulk-dialog').innerText()).includes(jaText['codes.bulk_pacing']));
 for(const width of [1280,360]){await page.setViewportSize({width,height:width===360?800:900});await page.waitForTimeout(50);await page.screenshot({path:path.join(root,`target/ui-codes-bulk-dialog-ja-${width}.png`)});}
 await page.setViewportSize({width:1280,height:900});
 await page.keyboard.press('Escape');await page.locator('#codes-bulk-dialog').waitFor({state:'detached'});
 await page.evaluate(theme=>{if(theme===undefined)delete document.documentElement.dataset.theme;else document.documentElement.dataset.theme=theme;},jaTheme);
 codeRedemption=jaAction;
 await page.locator('#codes-refresh').click();await page.locator('#codes-action').waitFor();await idle();
 codeRedemption={...codeRedemption,action_required:'cookie_invalid',action_retcode:-1071};
 await openMenu();await page.locator('#ahd-menu').getByRole('combobox',{name:'言語',exact:true}).selectOption('en');
 await page.waitForFunction(()=>document.documentElement.lang==='en');
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});
 codeHistory.splice(0,2);
 await page.locator('#codes-refresh').click();await page.locator('#codes-action').waitFor();await idle();
 // The notice's button opens the Cookie steps; pasting a Cookie without cookie_token_v2 over
 // one that redeems is warned about before saving.
 assert.equal(await page.locator('#codes-login-offer').innerText(),enText['codes.action_cookie_offer'],'without an stoken the notice offers the HoYoverse login');
 assert.equal(await page.locator('#codes-login').getAttribute('data-style'),'primary');
 await page.locator('#codes-action').getByRole('button',{name:enText['codes.open_link_tab'],exact:true}).click();await page.locator('#settings-tab-link[aria-selected=true]').waitFor();await idle();
 assert.ok((await page.locator('#hoyolab-cookie-redemption').textContent()).includes('account_id_v2'),'the steps name the redemption items');
 await page.locator('#hoyolab-cookie').fill('ltuid_v2=123; ltoken_v2=synthetic-browser-token; ltmid_v2=synthetic-mid');
 await page.locator('#hoyolab-cookie').blur();
 await page.locator('#hoyolab-cookie-redemption-warning').waitFor();
 assert.equal(await page.locator('#hoyolab-cookie-redemption-warning').innerText(),enText['hoyolab.cookie_redemption_dropped']);
 assert.equal(await page.locator('#hoyolab-cookie').getAttribute('aria-describedby'),'hoyolab-cookie-help hoyolab-cookie-redemption-warning');
 await page.locator('#hoyolab-cookie').fill('ltuid_v2=123; ltoken_v2=synthetic-browser-token; ltmid_v2=synthetic-mid; cookie_token_v2=v2_synthetic; account_id_v2=123');
 assert.equal(await page.locator('#hoyolab-cookie-redemption-warning').count(),0,'a Cookie with the redemption items needs no warning');
 await page.locator('#hoyolab-cookie').fill('');
 codeRedemption={...codeRedemption,action_required:null,action_at:null,action_retcode:null,cookie_verified_at:null,action_after_cookie_update:false};
 await page.locator('#settings-tab-codes').click();await page.locator('#settings-tab-codes[aria-selected=true]').waitFor();await idle();
 // Without the redemption Cookie: the notice leads to the link tab and "auto" cannot be chosen.
 codeRedemption={...codeRedemption,redemption_credentials:false};
 await page.locator('#codes-refresh').click();await page.locator('#codes-cookie-notice').waitFor();await idle();
 assert.ok(await page.locator('#code-mode-'+uid(6)+' option[value=auto]').isDisabled());
 assert.equal(await page.locator('#code-mode-'+uid(6)).getAttribute('aria-describedby'),'codes-cookie-body');
 await page.locator('#codes-cookie-notice').getByRole('button').click();await page.locator('#settings-tab-link[aria-selected=true]').waitFor();await idle();
 await page.locator('#hoyolab-cookie-redemption').waitFor({state:'attached'});
 assert.ok((await page.locator('#hoyolab-cookie-redemption').textContent()).includes('cookie_token_v2'),'the Cookie instructions name the extra items');
 // The steps are a folded procedure: one press on its header shows them.
 const cookieSteps=page.locator('details.hint-fold').filter({has:page.locator('#hoyolab-cookie-help')});
 assert.equal(await cookieSteps.evaluate(e=>e.open),false,'the steps start folded');
 await cookieSteps.locator(':scope > summary').click();
 assert.ok(await page.locator('#hoyolab-cookie-help').isVisible(),'the folded steps open on request');
 codeRedemption={...codeRedemption,redemption_credentials:true};
 // The dashboard hint: one chip, action required first, otherwise the codes redeemed in 24 hours.
 codeRedemption={...codeRedemption,action_required:'cookie_invalid',action_at:hoursAgo(1)};
 await page.locator('a.wordmark').click();await dashboard();await page.locator('#code-hint .status-mark[data-status=warn]').waitFor();
 assert.deepEqual(await page.locator('#code-hint .status-mark').evaluate(mark=>[mark.dataset.status,mark.querySelector('.status-short').textContent,mark.title]),['warn','Action needed','Code redemption needs action (see Settings, Codes)']);
 assert.ok((await page.locator('#code-hint').boundingBox()).height>=48,'code hint button meets 48px touch target');
 await page.locator('#code-hint').click();await idle();
 await page.waitForURL(origin+'/settings/codes');
 codeRedemption={...codeRedemption,action_required:null,action_at:null};
 await page.locator('a.wordmark').click();await dashboard();await page.locator('#code-hint .status-mark[data-status=done]').waitFor();
 assert.equal(await page.locator('#code-hint .status-mark').getAttribute('title'),'1 code redeemed in the last 24 hours','one code reads in the singular');
 assert.equal(await page.locator('#code-hint').count(),1,'one chip at most');
 assert.deepEqual(errors,[],'the codes tab raises no browser errors');
 // HoYoverse login and automatic renewal (approved mockup, variant A): the steps run inline in
 // the link tab, never in a dialog; Geetest is a local stand-in on its real URLs (the CSP is the
 // server's). Synthetic answers only, no HoYoverse request.
 stage='hoyoverse';
 const geetestLoads=[];
 const fakeGeetest=version=>`(function(){
  const init=function(params,ready){
   window.__fakeGeetestParams=params;window.__fakeGeetestShown=0;const on={};
   const widget={onReady:f=>{on.ready=f;},onSuccess:f=>{on.success=f;},onError:f=>{on.error=f;},onClose:f=>{on.close=f;},
    verify:()=>{window.__fakeGeetestShown++;},showCaptcha:()=>{window.__fakeGeetestShown++;},destroy:()=>{window.__fakeGeetestDestroyed=(window.__fakeGeetestDestroyed||0)+1;},
    getValidate:()=>${version}===3?{geetest_challenge:'c',geetest_validate:'v',geetest_seccode:'v|jordan'}:{lot_number:'l',pass_token:'p',gen_time:'1',captcha_output:'o',captcha_id:params.captchaId}};
   window.__fakeGeetest=on;ready(widget);setTimeout(()=>on.ready&&on.ready(),0);
  };
  if(${version}===3)window.initGeetest=init;else window.initGeetest4=init;
 })();`;
 await page.route(/^https:\/\/static\.geetest\.com\//,route=>{const url=route.request().url();geetestLoads.push(url);return route.fulfill({contentType:'text/javascript',body:fakeGeetest(url.includes('gt4')?4:3)});});
 const shots=!process.argv.includes('--normal-motion');
 const loginShot=async(name,{dialog=false}={})=>{
  if(!shots)return;
  for(const [width,theme] of [[1280,'light'],[1280,'dark'],[360,'light'],[360,'dark']]){
   await page.evaluate(theme=>{document.documentElement.dataset.theme=theme;},theme);
   await page.setViewportSize({width,height:width===360?800:900});await page.waitForTimeout(80);
   if(dialog)await page.locator('dialog[open] .actions').last().evaluate(e=>e.scrollIntoView({block:'end'}));
   await page.screenshot({path:path.join(root,`target/ui-hoyoverse-${name}-${width}-${theme}.png`),fullPage:!dialog});
  }
  await page.evaluate(()=>{document.documentElement.dataset.theme='dark';});
  await page.setViewportSize({width:1280,height:900});await page.waitForTimeout(50);
 };
 const metricValue=label=>page.locator('.link-tab .link-state > dl.metric-list .metric').filter({has:page.locator(`dt:text-is("${label}")`)}).locator('dd');
 const renewalValue=async()=>(await metricValue(enText['hoyolab.renewal_status']).innerText()).replace(/\s+/g,' ').trim();
 await settings('link');await page.locator('#hoyoverse-login').waitFor();await idle();
 // The link state arrives after the tab draws.
 if(verified)await page.waitForFunction(()=>[...document.querySelectorAll('.link-tab .link-state > dl.metric-list dd')].some(dd=>dd.innerText.trim()==='123'));
 if(!verified){
  // Unlinked: the login links the account; no stoken paste yet.
  assert.equal(await renewalValue(),enText['hoyolab.renewal_needs_link']);
  assert.equal(await page.locator('.advanced-fold').count(),0);
  await page.locator('#hoyoverse-login').click();await page.locator('#login-email').waitFor();
  assert.equal(await page.locator('#login-account-hint').count(),0,'no account hint before a link exists');
  assert.equal(await page.locator('#login-email').getAttribute('aria-describedby'),null);
  await page.locator('#login-cancel').click();await page.locator('#hoyoverse-login').waitFor();
  verified=true;cookieSaved=true;await page.reload();await page.locator('#renewal-remove, #hoyoverse-login').first().waitFor();await idle();
 }
 // Linked without an stoken: "not set up", the login is the primary action, the paste stays open.
 assert.equal(await renewalValue(),enText['hoyolab.renewal_off']);
 assert.equal(await metricValue(enText['hoyolab.renewed_at']).count(),0,'no last-renewal row without an stoken');
 assert.equal(await page.locator('#hoyoverse-login').getAttribute('data-style'),'primary');
 assert.equal(await page.locator('#renewal-remove').count(),0);
 assert.equal(await page.locator('#paste-title').innerText(),enText['hoyolab.paste_title']);
 // Settings grid: the link state and the renewal side by side, the paste across the row.
 assert.deepEqual(await page.locator('.link-tab > section').evaluateAll(sections=>sections.map(e=>[e.className,e.classList.contains('panel')])),[['panel form-stack link-state',true],['panel renewal-section page-stack',true],['panel paste-section page-stack wide',true]],'state, renewal, then the paste');
 assert.ok(await page.locator('.link-tab').evaluate(grid=>{const [state,renewal]=grid.querySelectorAll(':scope > section');const a=state.getBoundingClientRect(),b=renewal.getBoundingClientRect();return Math.abs(a.top-b.top)<1&&b.left>a.right;}),'at 1280px the state and renewal cards share a row');
 await loginShot('off');
 // The login form: focus moves to the section heading; the password is a current-password field.
 await page.locator('#hoyoverse-login').click();await page.locator('#login-email').waitFor();
 assert.equal(await page.evaluate(()=>document.activeElement.id),'renewal-title','the steps start at the section heading');
 await page.keyboard.press('Tab');
 assert.equal(await page.evaluate(()=>document.activeElement.id),'renewal-help-button','the heading\'s (?) comes first');
 await page.keyboard.press('Tab');
 assert.equal(await page.evaluate(()=>document.activeElement.id),'login-email','the email address is the next stop');
 assert.equal(await page.locator('#login-email').getAttribute('autocomplete'),'username');
 assert.equal(await page.locator('#login-password').getAttribute('autocomplete'),'current-password');
 assert.equal(await page.locator('#login-password').getAttribute('type'),'password');
 assert.equal(await page.locator('#login-account-hint').innerText(),enText['hoyoverse.account_hint'].replace('{uid}','123'));
 assert.equal(await page.locator('#login-privacy').innerText(),enText['hoyoverse.privacy']);
 assert.deepEqual(await page.locator('.login-steps li').evaluateAll(items=>items.map(item=>[item.className,item.getAttribute('aria-current')])),[['setup-step current','step'],['setup-step upcoming',null]]);
 assert.equal(await page.locator('.step-optional').count(),0,'the step list alone shows the steps');
 assert.ok(await page.locator('.renewal-section').evaluate(e=>e.classList.contains('wide')),'the running login takes the whole row');
 assert.equal(await page.locator('dialog[open]').count(),0,'the login never runs in a dialog');
 await loginShot('form');
 // A refused password: the field error, the password gone from the field and from storage.
 hoyoverseScript=['wrong_credentials'];
 await page.locator('#login-email').fill('someone@example.test');await page.locator('#login-password').fill('synthetic-hoyoverse-password');
 await page.locator('#login-submit').click();await page.locator('#login-password-error').waitFor();
 assert.equal(await page.locator('#login-password-error').innerText(),enText['hoyoverse.err_password']);
 assert.equal(await page.locator('#login-password').getAttribute('aria-invalid'),'true');
 assert.equal(await page.locator('#login-password').getAttribute('aria-describedby'),'login-privacy login-password-error');
 assert.equal(await page.locator('#login-password').inputValue(),'','the password never stays after it was sent');
 assert.equal(await page.locator('#login-email').inputValue(),'someone@example.test');
 assert.ok(!(await page.evaluate(()=>JSON.stringify({...localStorage})+JSON.stringify({...sessionStorage}))).includes('synthetic-hoyoverse-password'),'nothing stores the password');
 assert.deepEqual(hoyoverseRequests.at(-1),{path:'/api/v1/me/hoyolab/login',account:'someone@example.test'});
 await loginShot('error-password');
 // Too many attempts with and without a time; HoYoverse unreachable; an expired attempt.
 for(const [code,text] of [['rate_limited',/^Too many login attempts\. Try again after .*\d\d:\d\d\.$/],['upstream_unreachable',new RegExp('^'+enText['hoyoverse.err_unreachable'].replace(/\./g,'\\.')+'$')]]){
  hoyoverseScript=[code];await page.locator('#login-password').fill('synthetic-hoyoverse-password');
  await page.locator('#login-submit').click();
  await page.waitForFunction(source=>new RegExp(source).test(document.querySelector('#login-error')?.innerText||''),text.source);
  assert.equal(await page.locator('#login-error').getAttribute('role'),'alert');
  if(code==='rate_limited')await loginShot('error-rate');
 }
 // CAPTCHA (v4): Geetest's stand-in is loaded from its own host and opened in its popup; the
 // shell stays usable while the result travels.
 hoyoverseScript=['captcha4'];await page.locator('#login-password').fill('synthetic-hoyoverse-password');
 await page.locator('#login-submit').click();await page.locator('#login-captcha[data-phase=shown]').waitFor();
 assert.ok(geetestLoads.some(url=>url==='https://static.geetest.com/v4/gt4.js'),'the official v4 loader is requested');
 assert.ok(await page.locator('script[src*="hoyoverse-captcha"]').count()===1,'the bridge comes from the dashboard itself');
 assert.deepEqual(await page.evaluate(()=>{const p=window.__fakeGeetestParams;return [p.captchaId,p.riskType,p.product,p.apiServers,JSON.parse(p.userInfo).session_id,window.__fakeGeetestShown];}),['synthetic-captcha-id','slide','bind',['gcaptcha4.captchami.com'],'synthetic-session-4',1]);
 assert.equal(await page.locator('meta[name=referrer]').getAttribute('content'),'no-referrer','Geetest gets no Referer');
 assert.deepEqual(await page.locator('.login-steps li .step-label').allInnerTexts(),['Sign-in','Check','Done']);
 assert.equal(await page.evaluate(()=>document.activeElement.id),'renewal-title','each new step is announced at the heading');
 await loginShot('captcha');
 let releaseCaptcha;const heldCaptcha=new Promise(resolve=>{releaseCaptcha=resolve;});let captchaHeld=0;
 const holdCaptcha=async route=>{captchaHeld++;await heldCaptcha;await route.fallback();};
 await page.route(url=>url.pathname==='/api/v1/me/hoyolab/login/captcha',holdCaptcha);
 hoyoverseScript=['email'];
 await page.evaluate(()=>window.__fakeGeetest.success());
 await page.locator('.login-busy').waitFor();
 assert.equal(await page.locator('.login-busy').innerText(),enText['hoyoverse.sending']);
 assert.equal(await page.evaluate(()=>document.querySelector('fieldset.app-shell').disabled),false,'a HoYoverse wait never locks the shell');
 assert.equal(await page.locator('#captcha-reload').getAttribute('aria-disabled'),'true');
 assert.deepEqual(errors,[],'the widget result raises no browser error');
 await loginShot('sending');
 releaseCaptcha();await page.locator('#login-code').waitFor();await page.unroute(url=>url.pathname==='/api/v1/me/hoyolab/login/captcha',holdCaptcha);
 assert.equal(captchaHeld,1);
 assert.deepEqual(hoyoverseRequests.at(-1).body,{version:4,session_id:'synthetic-session-4',captcha_id:'synthetic-captcha-id',lot_number:'l',pass_token:'p',gen_time:'1',captcha_output:'o'});
 assert.ok(await page.evaluate(()=>window.__fakeGeetestDestroyed>=1),'leaving the step removes the widget');
 // The email code: a one-time-code field, the resend countdown, a wrong code beside the field.
 assert.equal(await page.locator('#login-code').getAttribute('autocomplete'),'one-time-code');
 assert.equal(await page.locator('#login-code').getAttribute('inputmode'),'numeric');
 assert.equal(await page.locator('#login-code-hint').innerText(),enText['hoyoverse.email_body'].replace('{email}','s***@example.test'));
 assert.match(await page.locator('#login-resend').innerText(),/^Resend code \(in \d+s\)$/);
 assert.ok(await page.locator('#login-resend').isDisabled());
 assert.deepEqual(await page.locator('.login-steps li .step-label').allInnerTexts(),['Sign-in','Check','Email code','Done']);
 await loginShot('email');
 hoyoverseScript=['code_wrong'];await page.locator('#login-code').fill('482 913');await page.locator('#login-code-submit').click();
 await page.locator('#login-code-error').waitFor();
 assert.equal(await page.locator('#login-code-error').innerText(),enText['hoyoverse.err_code_wrong']);
 assert.deepEqual(hoyoverseRequests.at(-1).body,{code:'482913'},'spaces are dropped before sending');
 await loginShot('error-code');
 // Stored: the stoken is saved, renewal is on, the paste folds away with Sync outside.
 hoyoverseScript=['linked'];await page.locator('#login-code-submit').click();await page.locator('#login-done').waitFor();
 assert.equal(await page.locator('#login-done strong').innerText(),enText['hoyoverse.success_title']);
 assert.equal(await page.locator('#login-done p').innerText(),enText['hoyoverse.success_body']);
 await page.waitForFunction(text=>[...document.querySelectorAll('.link-tab .link-state > dl .metric')].some(m=>m.querySelector('dd')?.innerText.replace(/\s+/g,' ').trim()===text),enText['hoyolab.renewal_on']);
 assert.equal(await metricValue(enText['hoyolab.renewed_at']).innerText(),enText['hoyolab.renewal_never']);
 assert.equal(await page.locator('details.paste-fold').evaluate(e=>e.open),false,'the Cookie paste folds while renewal works');
 assert.equal(await page.locator('.link-state #hoyolab-sync').count(),1,'Sync UIDs sits with the link state, outside the fold');
 assert.deepEqual(await page.locator('.login-steps li').evaluateAll(items=>items.map(item=>item.className)),['setup-step done','setup-step done','setup-step done','setup-step current']);
 await loginShot('success');
 await page.locator('#login-close').click();await page.locator('#renewal-remove').waitFor();
 assert.equal(await page.locator('#hoyoverse-login').innerText(),enText['hoyoverse.relogin']);
 assert.equal(await page.locator('#hoyoverse-login').getAttribute('data-style'),'secondary');
 await loginShot('on');
 // Turning renewal off asks first and keeps the Cookie.
 await page.locator('#renewal-remove').click();await page.locator('#remove-stoken-dialog[open]').waitFor();
 assert.equal(await page.locator('#remove-stoken-dialog p').innerText(),enText['hoyolab.renewal_remove_body']);
 await loginShot('remove-dialog',{dialog:true});
 await page.locator('#remove-stoken-dialog').getByRole('button',{name:enText['hoyolab.renewal_remove'],exact:true}).click();
 await page.locator('.status.success').getByText(enText['hoyolab.renewal_removed'],{exact:true}).waitFor();await idle();
 assert.equal(await renewalValue(),enText['hoyolab.renewal_off']);
 // CAPTCHA v3, a failed check, a new check, and cancel (the attempt is dropped on the server).
 await page.locator('#hoyoverse-login').click();await page.locator('#login-email').fill('someone@example.test');
 hoyoverseScript=['captcha3'];await page.locator('#login-password').fill('synthetic-hoyoverse-password');await page.locator('#login-submit').click();
 await page.locator('#login-captcha[data-phase=shown]').waitFor();
 assert.ok(geetestLoads.includes('https://static.geetest.com/static/js/gt.0.5.0.js'),'the official v3 loader is requested');
 assert.deepEqual(await page.evaluate(()=>{const p=window.__fakeGeetestParams;return [p.gt,p.challenge,p.api_server,p.product,p.https];}),['synthetic-gt','synthetic-challenge','api-na.geetest.com','bind',true]);
 hoyoverseScript=['captcha_failed'];await page.evaluate(()=>window.__fakeGeetest.success());
 await page.locator('#login-error').waitFor();
 assert.equal(await page.locator('#login-error').innerText(),enText['hoyoverse.err_captcha_failed']);
 assert.equal(await page.locator('#login-captcha').count(),0,'a failed check needs a new one');
 assert.equal(await page.locator('#captcha-reload').getAttribute('data-style'),'primary');
 await loginShot('error-captcha');
 hoyoverseScript=['captcha3'];await page.locator('#captcha-reload').click();await page.locator('#login-captcha[data-phase=shown]').waitFor();
 assert.equal(await page.locator('#login-error').count(),0);
 // The widget's own error (an expired check) is shown without leaving the step.
 await page.evaluate(()=>window.__fakeGeetest.error());await page.locator('#login-error').waitFor();
 assert.equal(await page.locator('#login-error').innerText(),enText['hoyoverse.err_captcha_expired']);
 const cancels=counts.get('/api/v1/me/hoyolab/login')||0;
 await page.locator('#login-cancel').click();await page.locator('#hoyoverse-login').waitFor();
 await page.waitForFunction(()=>true);await page.waitForTimeout(100);
 assert.ok((counts.get('/api/v1/me/hoyolab/login')||0)>cancels,'cancel drops the attempt on the server');
 assert.equal(hoyoverseAttempt,null);
 // Another account, an unexpected answer, an expired attempt: no number, start over.
 const startLogin=async code=>{hoyoverseScript=[code];await page.locator('#login-email').fill('someone@example.test');await page.locator('#login-password').fill('synthetic-hoyoverse-password');await page.locator('#login-submit').click();await page.locator('#login-error').waitFor();};
 await page.locator('#hoyoverse-login').click();await startLogin('account_mismatch');
 assert.equal(await page.locator('#login-error strong').innerText(),enText['hoyoverse.err_mismatch_title']);
 assert.equal(await page.locator('#login-error p').innerText(),enText['hoyoverse.err_mismatch'].replace('{got}','456').replace('{uid}','123'));
 assert.equal(await page.locator('.login-steps').count(),0,'a stopped login shows no progress');
 await loginShot('error-mismatch');
 await page.locator('#login-start-over').click();await startLogin('upstream_unknown');
 assert.equal(await page.locator('#login-error p').innerText(),enText['hoyoverse.err_unknown']);
 assert.doesNotMatch(await page.locator('.renewal-section').innerText(),/-?\d{3,}/,'no upstream number on screen');
 await loginShot('error-unknown');
 await page.locator('#login-start-over').click();await startLogin('login_not_started');
 assert.equal(await page.locator('#login-error').innerText(),enText['hoyoverse.err_attempt_expired']);
 await page.locator('#login-cancel').click();await page.locator('#hoyoverse-login').waitFor();
 // A pasted stoken: the v2 form and the linked Cookie's mid; saving never contacts HoYoverse.
 await page.locator('.advanced-fold summary').click();await page.locator('#stoken-value').waitFor();
 assert.equal(await page.locator('#stoken-value').getAttribute('autocomplete'),'off');
 await page.locator('#stoken-value').fill('synthetic-v1-stoken');await page.locator('#stoken-mid').fill('synthetic-mid');
 await page.locator('#stoken-save').click();
 assert.equal(await page.locator('#stoken-format').getAttribute('class'),'field-error');
 assert.equal(await page.locator('#stoken-value').getAttribute('aria-invalid'),'true');
 assert.equal(stokenPastes.length,0,'a v1 stoken is not sent');
 await page.locator('#stoken-value').fill('v2_synthetic-pasted');await page.locator('#stoken-mid').fill('other-mid');
 await page.locator('#stoken-save').click();await page.locator('#stoken-mid-error').waitFor();await idle();
 assert.equal(await page.locator('#stoken-mid-error').innerText(),enText['hoyolab.mid_mismatch']);
 await loginShot('advanced-error');
 await page.locator('#stoken-mid').fill('synthetic-mid');await page.locator('#stoken-save').click();
 await page.locator('.status.success').getByText(enText['hoyolab.stoken_saved'],{exact:true}).waitFor();await idle();
 assert.equal(await renewalValue(),enText['hoyolab.renewal_on']);
 assert.equal(await page.locator('#stoken-value').count()===0||await page.locator('#stoken-value').inputValue()==='',true,'the pasted stoken is cleared');
 // HoYoverse refused the stored stoken: the failure, the login offered first, no number.
 hoyoverseRenewal={renewal_credentials:false,renewal_rejected:true,renewal_rejected_at:hoursAgo(2)};
 await page.reload();await page.locator('#renewal-failed').waitFor();await idle();
 assert.match(await page.locator('#renewal-failed').innerText(),/^Automatic renewal failed at .*\d\d:\d\d\. Log in to HoYoverse again\.$/);
 assert.equal(await renewalValue(),enText['hoyolab.renewal_failed']);
 assert.equal(await page.locator('#hoyoverse-login').getAttribute('data-style'),'primary');
 assert.equal(await page.locator('#renewal-remove').count(),1);
 await loginShot('renew-failed');
 // The Codes tab: the renewal notice with "log in again", which opens the link tab's login.
 codeRedemption={...codeRedemption,action_required:'cookie_invalid',action_at:hoursAgo(1),remedy:'hoyoverse_login'};
 await page.locator('#settings-tab-codes').click();await page.locator('#codes-action').waitFor();await idle();
 assert.equal(await page.locator('#codes-action strong').innerText(),enText['codes.action_renewal_title']);
 assert.doesNotMatch(await page.locator('#codes-action').innerText(),/1071/);
 assert.equal(await page.locator('#codes-relogin').getAttribute('data-style'),'primary');
 await loginShot('codes-notice');
 await page.locator('#codes-relogin').click();await page.locator('#login-email').waitFor();
 assert.equal(new URL(page.url()).pathname,'/settings/link');
 assert.equal(await page.evaluate(()=>document.activeElement.id),'renewal-title');
 await page.locator('#login-cancel').click();await page.locator('#hoyoverse-login').waitFor();
 codeRedemption={...codeRedemption,action_required:null,action_at:null,remedy:null};
 // The dashboard's login-bonus notice says the same and offers the login.
 rewardSettings[0].auth_status='cookie_invalid';
 await page.locator('a.wordmark').click();await dashboard();await page.locator('#relogin-genshin').waitFor();
 assert.ok((await page.locator('.bonus-attention').first().innerText()).startsWith(enText['dashboard.renewal_failed']));
 await loginShot('dashboard-notice');
 await page.locator('#relogin-genshin').click();await page.locator('#login-email').waitFor();
 await page.locator('#login-cancel').click();await page.locator('#hoyoverse-login').waitFor();
 rewardSettings[0].auth_status='ready';hoyoverseRenewal={renewal_credentials:false,renewal_rejected:false};hoyoverseScript=[];
 assert.deepEqual(errors,[],'the HoYoverse login raises no browser errors');
 await page.unroute(/^https:\/\/static\.geetest\.com\//);
 await settings('notifications');
 // Settings transfer: download the export, reject unreadable or invalid files, preview, then apply.
 await page.locator('#settings-tab-transfer').click();await idle();
 await page.waitForURL(origin+'/settings/transfer');
 assert.equal(await page.title(),'Settings transfer – AHD');
 assert.equal(await page.locator('#settings-panel > .settings-grid').evaluate(grid=>getComputedStyle(grid).alignItems),'start','short settings cards do not stretch into hollow boxes');
 const [download]=await Promise.all([page.waitForEvent('download'),page.locator('#transfer-download').click()]);
 assert.equal(download.suggestedFilename(),'ahd-settings-2026-11-09.json');
 assert.deepEqual(JSON.parse(fs.readFileSync(await download.path(),'utf8')),settingsExport,'the download is the export as returned');
 await page.locator('.status.success').getByText('Settings downloaded.',{exact:true}).waitFor();
 const settingsFile=page.locator('#settings-file');
 assert.ok((await settingsFile.boundingBox()).height>=48,'the file input uses the 48px field');
 const choose=async(name,content)=>{await settingsFile.setInputFiles({name,mimeType:'application/json',buffer:Buffer.from(content)});await idle();};
 const importsBefore=settingsImports.length;
 await choose('broken.json','not json');
 await page.locator('#settings-file-error').getByText('The file is not valid JSON.',{exact:true}).waitFor();
 assert.equal(await settingsFile.getAttribute('aria-invalid'),'true');
 assert.equal(await settingsFile.getAttribute('aria-describedby'),'settings-file-error');
 await choose('large.json',JSON.stringify({...settingsExport,padding:'x'.repeat(17000)}));
 await page.locator('#settings-file-error').getByText('The file is too large to import (16 KiB at most).',{exact:true}).waitFor();
 assert.equal(settingsImports.length,importsBefore,'unreadable files are never sent');
 await choose('newer.json',JSON.stringify({...settingsExport,version:2}));
 const problems=page.locator('#transfer-problems');
 await problems.waitFor();
 assert.equal(await settingsFile.getAttribute('aria-invalid'),'false');
 assert.ok((await problems.innerText()).includes('version · Unsupported format or version'));
 assert.equal(await page.locator('#transfer-apply').count(),0,'a file with problems cannot be applied');
 assert.deepEqual(settingsImports.map(entry=>entry.path),['/api/v1/me/settings/import/preview']);
 await page.locator('#transfer-cancel').click();
 await problems.waitFor({state:'detached'});
 await page.waitForFunction(()=>document.activeElement?.id==='settings-file',null,{timeout:3000});
 const chosen={...settingsExport,rewards:[{game_kind:'genshin',enabled:true,local_time:'07:30'}]};
 await choose('ahd-settings.json',JSON.stringify(chosen));
 const changes=page.locator('#transfer-changes li');
 await changes.first().waitFor();
 assert.deepEqual(settingsImports.at(-1),{path:'/api/v1/me/settings/import/preview',body:chosen});
 assert.equal(await page.locator('#transfer-changes-title').innerText(),'Settings that change (4)');
 assert.deepEqual(await changes.evaluateAll(rows=>rows.map(row=>[...row.children].map(cell=>cell.innerText))),[
  ['Genshin Impact · automatic claim time','06:00 → 07:30'],
  ['Genshin Impact UID 600000005 · shown on the dashboard','Visible → Hidden'],
  ['Webhook · Login bonus claimed','OFF → ON'],
  ['Warn this many hours before resin or stamina is full','2 h → 6 h'],
 ]);
 assert.deepEqual(await page.locator('#transfer-skipped li').evaluateAll(rows=>rows.map(row=>[...row.children].map(cell=>cell.innerText))),[['Honkai: Star Rail UID 900000001','This account has no such UID (it is not added)']]);
 await page.locator('#transfer-webhook-note').getByText('The exporting account had a Webhook. The URL is never saved, so set it again on the Notifications tab.',{exact:true}).waitFor();
 assert.doesNotMatch(await page.locator('#settings-panel').innerText(),/events\.|resin_warn_hours|uid_not_found/,'no raw API names');
 await page.locator('#transfer-apply').click();
 await page.locator('.status.success').getByText('Settings imported.',{exact:true}).waitFor();
 assert.deepEqual(settingsImports.at(-1),{path:'/api/v1/me/settings/import',body:chosen},'apply sends the previewed file');
 await page.locator('#transfer-changes').waitFor({state:'detached'});
 await page.waitForFunction(()=>document.activeElement?.id==='settings-file',null,{timeout:3000});
 assert.equal(await settingsFile.inputValue(),'','the applied file is cleared');
 await page.locator('a.wordmark').click();await dashboard();
 assert.equal(new URL(page.url()).pathname,'/dashboard');
 assert.equal(new URL(page.url()).hash,'');
 assert.ok((await page.locator('a.wordmark').getAttribute('aria-label')).startsWith('AHD'),'signed-in wordmark keeps AHD in its accessible name');
 await page.goto(origin+'/settings');
 await page.locator('#settings-tab-uids[aria-selected=true]').waitFor();await idle();
 await page.waitForURL(origin+'/settings/games');
 await page.locator('a.wordmark').click();await dashboard();
 await page.goto(origin+'/login');await dashboard();
 // Public docs skip /me; leaving them checks the session instead of assuming sign-out.
 const apiTitle=JSON.parse(fs.readFileSync(path.join(root,'docs/dashboard-api.json'),'utf8')).info.title;
 const meBeforeDocs=counts.get('/api/v1/me');
 await page.goto(origin+'/docs');await page.getByRole('heading',{name:apiTitle,exact:true}).waitFor();
 assert.equal(counts.get('/api/v1/me'),meBeforeDocs,'docs entry makes no session request');
 await page.getByRole('heading',{name:'API documentation',exact:true,level:1}).waitFor();
 assert.equal(await page.locator('.docs-summary table th[scope="col"]').count(),2,'docs table headers declare scope="col"');
 assert.equal(await page.locator('.docs-summary .table-wrap[role="region"][tabindex="0"]').count(),1,'docs table wrap is a focusable region');
 assert.equal(await page.locator('main#content.container header, main#content .topbar').count(),0,'the header sits outside main');
 await page.locator('a.wordmark').click();await dashboard();
 assert.equal(await page.locator('#login-username').count(),0,'a valid session survives leaving docs');
 assert.equal(counts.get('/api/v1/me'),meBeforeDocs+1);
 const docsReads=counts.get('/openapi.json');
 stage='events';
 // Events and banners live on their own page, first in the menu (the logo leads to the dashboard).
 await openMenu();
 assert.deepEqual((await page.locator('#ahd-menu nav > :is(button,a)').evaluateAll(items=>items.map(item=>item.textContent.trim()))).slice(0,3),['Events','HoYoLAB','Settings'],'Events is the first menu entry');
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});await settled();
 const calendarReads=()=>[...counts.entries()].filter(([key])=>key.endsWith('/calendar')).reduce((sum,[,count])=>sum+count,0);
 assert.equal(calendarReads(),0,'nothing read a calendar before the events page opened');
 await menu('Events');await page.waitForURL(origin+'/events');
 await page.getByRole('heading',{name:'Events',exact:true,level:1}).waitFor();
 assert.equal(await page.title(),'Events – AHD');
 const genshinEvents=page.locator('#events-panel-genshin'),starrailEvents=page.locator('#events-panel-starrail');
 const genshinTimeline=genshinEvents.locator('table.event-timeline');
 await genshinTimeline.locator('tr.tl-row').first().waitFor();
 await starrailEvents.getByText('Nothing is running or announced.',{exact:true}).waitFor();
 assert.equal([...counts.keys()].filter(key=>key.endsWith('/calendar')).length,2,'one UID per game is read');
 for(const n of [3,4])assert.equal(counts.get('/api/v1/game-accounts/'+uid(n)+'/calendar')||0,0,'hidden or undetected UIDs never load the calendar');
 assert.deepEqual(errors,[],'the events page renders under the CSP without errors');
 // Wide screens: both games stacked, each a horizontal timeline; the list stays as readers' text.
 assert.equal(await genshinEvents.getAttribute('role'),'region');
 assert.ok(await page.locator('#events-panels').evaluate(grid=>{const [a,b]=[...grid.children].map(panel=>panel.getBoundingClientRect());return b.top>=a.bottom&&Math.abs(a.width-b.width)<1;}),'the game panels stack at full width');
 assert.equal(await genshinTimeline.getAttribute('aria-hidden'),'true','the drawn timeline is decorative');
 assert.ok(await genshinTimeline.isVisible());
 const genshinList=genshinEvents.locator('.event-list');
 assert.ok(await genshinList.evaluate(list=>{const box=list.getBoundingClientRect();return box.width<=1&&box.height<=1;}),'the list is visually hidden beside the timeline');
 await genshinEvents.getByRole('heading',{name:'Running now',exact:true,level:3}).waitFor({state:'attached'});
 // The summary is chips: a status symbol, the count or time left on screen, the sentence for readers.
 const eventChips=panel=>panel.locator('.event-chip').evaluateAll(chips=>chips.map(chip=>[chip.dataset.chip,chip.querySelector('.status-mark').dataset.status,chip.querySelector('.status-short').textContent,chip.querySelector('.visually-hidden').textContent,chip.querySelector('.status-mark').title,chip.querySelectorAll('svg[aria-hidden=true]').length]));
 assert.deepEqual(await eventChips(genshinEvents),[['running','running','2','2 running','2 running',1],['upcoming','upcoming','1','1 upcoming','1 upcoming',1],['next-end','waiting','1d 6h','next ends in 1d 6h','next ends in 1d 6h',1]]);
 // The heading is the dashboard's: the game mark, the name, then the clock with the short age.
 assert.equal(await genshinEvents.locator('.card-heading .game-title svg.game-mark[aria-hidden=true]').count(),1,'the panel heading carries the game mark');
 assert.equal(await genshinEvents.locator('.card-heading .game-title').innerText(),'Genshin Impact');
 assert.match(await genshinEvents.locator('.card-heading .freshness time').innerText(),/^2\d min ago$/);
 assert.match(await genshinEvents.locator('.card-heading .freshness .visually-hidden').textContent(),/^Updated 2\d min ago$/);
 assert.match(await genshinEvents.locator('.events-source .visually-hidden').textContent(),/^Progress shown for UID 60000000[56]$/,'event progress names its UID');
 assert.match(await genshinEvents.locator('.events-source span[aria-hidden=true]').textContent(),/^UID 60000000[56]$/);
 assert.deepEqual(await genshinTimeline.locator('tr.tl-lane th').allInnerTexts(),['Wishes','Events'],'banners come first');
 const timelineRows=await genshinTimeline.locator('tr.tl-row').evaluateAll(rows=>rows.map(row=>[row.dataset.kind,row.querySelector('.tl-name').textContent,row.querySelector('.tl-left')?.title??null,(mark=>mark?(mark.title||mark.textContent):null)(row.querySelector('.tl-status .status-mark')),row.querySelector('.tl-bar').dataset.upcoming]));
 assert.deepEqual(timelineRows,[
  ['character_banner','Synthetic Wish','2d 3h left',null,'false'],
  ['weapon_banner','Weapon Event Wish','Starts in 3d 1h',null,'true'],
  ['event','Synthetic Event','1d 6h left','Progress 2/3','false']]);
 // On screen: a type icon per row, and symbols with the short forms (time left, 2/3).
 assert.deepEqual(await genshinTimeline.locator('tr.tl-row').evaluateAll(rows=>rows.map(row=>[row.querySelectorAll('.tl-title > svg[aria-hidden=true]').length,row.querySelector('.tl-left').dataset.status,row.querySelector('.tl-left .status-short').textContent,(mark=>mark?[mark.dataset.status,mark.querySelector('.status-short').textContent]:null)(row.querySelector('.tl-status .status-mark'))])),[[1,'waiting','2d 3h',null],[1,'upcoming','3d 1h',null],[1,'waiting','1d 6h',['open','2/3']]]);
 assert.equal(await genshinTimeline.locator('tr.tl-lane .tl-lane-title > svg[aria-hidden=true]').count(),2,'each lane title leads with its type icon');
 assert.ok(!(await genshinEvents.innerText()).includes('Synthetic Ended'),'ended items are not shown');
 // Every row spans the whole axis (colspans add up to one column per day), and today is marked.
 const axis=await genshinTimeline.evaluate(table=>{const days=table.querySelectorAll('col').length;const span=row=>[...row.cells].reduce((sum,cell)=>sum+cell.colSpan,0);return {days,rows:[...table.querySelectorAll('tr')].map(span),now:[...table.tBodies[0].rows].map(row=>row.querySelectorAll('svg.tl-now').length),nowX:(xs=>Math.max(...xs)-Math.min(...xs))([...table.querySelectorAll('svg.tl-now line')].map(line=>line.getBoundingClientRect().x)),label:table.querySelector('th[data-today=true] .tl-today-label')?.textContent,width:table.getBoundingClientRect().width,panel:table.closest('.panel').getBoundingClientRect().width};});
 assert.ok(axis.days>=14&&axis.rows.every(width=>width===axis.days),'every row spans the axis: '+JSON.stringify(axis.rows));
 assert.ok(axis.now.every(count=>count===1),'one now line crosses every row');
 assert.ok(axis.nowX<1.5,'the now line is one straight vertical line: '+axis.nowX);assert.equal(axis.label,'Today');
 assert.ok(axis.width<=axis.panel,'the timeline fits its card');
 const wishBar=genshinTimeline.locator('tr.tl-row').first();
 assert.equal(await wishBar.locator('.calendar-featured').textContent(),'Synthetic Five · Synthetic Four · Synthetic Four B','rate-up items sit on the bar');
 const timelineIcon=wishBar.locator('img.featured-icon');
 assert.equal(await timelineIcon.getAttribute('src'),bannerIcon);
 assert.equal(await timelineIcon.getAttribute('referrerpolicy'),'no-referrer');
 await page.waitForFunction(()=>[...document.querySelectorAll('.event-timeline img')].every(image=>image.complete&&image.naturalWidth>0),'official-host banner icons load under production CSP');
 await timelineIcon.dispatchEvent('error');await timelineIcon.waitFor({state:'detached'});
 assert.equal(await wishBar.locator('.featured').first().innerText(),'Synthetic Five','a failed icon keeps the name');
 assert.match(await wishBar.locator('.tl-period').getAttribute('title'),/^\d\d\/\d\d \d\d:\d\d JST – \d\d\/\d\d \d\d:\d\d JST$/);
 // The readers' list carries the same items with machine-readable times.
 assert.deepEqual(await genshinList.locator('section[data-phase=running] li.event-card .calendar-name').allTextContents(),['Synthetic Wish','Synthetic Event']);
 assert.deepEqual(await genshinList.locator('section[data-phase=upcoming] li.event-card .calendar-name').allTextContents(),['Weapon Event Wish']);
 assert.match(await genshinList.locator('section[data-phase=upcoming] h4.event-node').textContent(),/^Starts \d\d\/\d\d$/);
 assert.ok(await genshinList.locator('li.event-card time[datetime]').evaluateAll(times=>times.length>=5&&times.every(time=>!Number.isNaN(Date.parse(time.getAttribute('datetime'))))),'every time has a machine-readable datetime');
 assert.match(await genshinList.locator('.event-now time').textContent(),/^\d\d\/\d\d \d\d:\d\d$/);
 assert.match(await genshinList.locator('.event-now time').getAttribute('title'),/^\d\d\/\d\d \d\d:\d\d JST$/);
 // Each card names its type through the icon; countdowns and progress read as sentences.
 assert.deepEqual(await genshinList.locator('li.event-card').evaluateAll(cards=>cards.map(card=>[(icon=>[icon.getAttribute('role'),icon.getAttribute('aria-label'),icon.title])(card.querySelector('.event-kind')),card.querySelector('.calendar-left .visually-hidden').textContent,card.querySelector('.calendar-status .visually-hidden')?.textContent??null])),[[['img','Wishes','Wishes'],'2d 3h left',null],[['img','Events','Events'],'1d 6h left','Progress 2/3'],[['img','Wishes','Wishes'],'Starts in 3d 1h',null]]);
 assert.deepEqual(await genshinList.locator('.event-phase h3').evaluateAll(headings=>headings.map(heading=>[heading.textContent,heading.querySelectorAll('svg[aria-hidden=true]').length])),[['Running now',1],['Upcoming',1]]);
 await page.screenshot({path:path.join(root,'target/ui-events-desktop-dark.png'),fullPage:true});
 // Refresh: a failed refresh keeps the timeline and says so; a failed first fetch says only why;
 // a server without the endpoint says the calendar could not be loaded.
 const genshinRefresh=page.locator('#events-refresh-genshin');
 calendarMode='error';await genshinRefresh.click();
 await genshinEvents.getByText('Could not refresh the calendar (showing the last one)',{exact:true}).waitFor();
 assert.equal(await genshinTimeline.locator('tr.tl-row').count(),3,'the last timeline stays');
 assert.equal(await genshinEvents.locator('.warning-line[data-status=warn]').count(),1,'a failed refresh over shown content is a warning, not a failed fetch');
 assert.ok(await genshinRefresh.evaluate(button=>button===document.activeElement),'refresh keeps keyboard focus');
 calendarMode='failed';await page.locator('#events-refresh-starrail').click();
 await starrailEvents.getByText('Could not load the calendar (The HoYoLAB battle record is private)',{exact:true}).waitFor();
 assert.equal(await starrailEvents.locator('tr.tl-row, li.event-card').count(),0,'no calendar is invented after a failed fetch');
 assert.equal(await starrailEvents.locator('.warning-line[data-status=failed]').count(),1,'a failed fetch carries the failed symbol');
 assert.equal(await starrailEvents.locator('.event-chips').count(),0,'no summary without a calendar');
 calendarMode='missing';await page.locator('#events-refresh-starrail').click();
 await starrailEvents.getByText('Could not load the calendar.',{exact:true}).waitFor();
 calendarMode=null;await page.locator('#events-refresh-starrail').click();
 await starrailEvents.getByText('Nothing is running or announced.',{exact:true}).waitFor();
 await genshinRefresh.click();await genshinEvents.locator('.warning').waitFor({state:'detached'});
 // A realistic calendar (4 banners, 10 events, 3 announced, long names) at every width and theme.
 calendarMode='many';await genshinRefresh.click();await page.locator('#events-refresh-starrail').click();
 await genshinTimeline.locator('tr.tl-row').nth(18).waitFor();await starrailEvents.locator('tr.tl-row').nth(3).waitFor();
 assert.deepEqual((await eventChips(genshinEvents)).map(chip=>chip.slice(0,4)).slice(0,3),[['running','running','14','14 running'],['upcoming','upcoming','3','3 upcoming'],['undated','unknown','2','2 with unknown period']]);
 assert.equal(await genshinTimeline.locator('tr.tl-row .tl-title > svg').count(),19,'every row has its type icon');
 // Items without any known period: their own group of labels without a bar, off the axis and the now line.
 assert.deepEqual(await genshinTimeline.locator('tr.tl-lane th').allInnerTexts(),['Wishes','Events','Period unknown']);
 const undatedRows=await genshinTimeline.evaluate(table=>{const days=table.querySelectorAll('col').length;return [...table.querySelectorAll('tr.tl-row[data-undated=true]')].map(row=>({name:row.querySelector('.tl-name').textContent,bars:row.querySelectorAll('.tl-bar').length,period:row.querySelectorAll('.tl-period').length,now:row.querySelectorAll('svg.tl-now').length,cells:row.cells.length,full:row.cells[0].colSpan===days,border:getComputedStyle(row.querySelector('.tl-label')).borderTopWidth,status:(mark=>mark?(mark.title||mark.textContent):null)(row.querySelector('.tl-status .status-mark'))}));});
 assert.deepEqual(undatedRows.map(row=>[row.name,row.status]),[['Synthetic Undated Record','Not completed'],['Synthetic Undated Leyline','Progress 0/3']]);
 assert.ok(undatedRows.every(row=>row.bars===0&&row.period===0&&row.now===0&&row.cells===1&&row.full&&row.border==='0px'),'an undated item is a label, not a bar across the axis: '+JSON.stringify(undatedRows));
 assert.equal(await genshinTimeline.locator('tr.tl-row:not([data-undated]) .tl-bar').count(),17,'every dated item keeps its bar');
 assert.deepEqual(await genshinTimeline.locator('.tl-bar[data-clip]').evaluateAll(bars=>bars.map(bar=>bar.dataset.clip)),['start','start','start','end'],'items beyond the axis are clipped at its edges');
 const fits=async label=>assert.ok(await page.locator('main.container').evaluate(e=>e.scrollWidth<=e.clientWidth),label+' fits without sideways scrolling');
 await fits('1280px');
 await page.screenshot({path:path.join(root,'target/ui-events-1280-dark.png'),fullPage:true});
 await auditLayout('events-1280-dark');
 await captureVisual('events-1280-dark');
 await openMenu();await page.locator('#ahd-menu').getByRole('combobox',{name:'Theme',exact:true}).selectOption('light');
 await page.waitForFunction(()=>document.documentElement.dataset.theme==='light');
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});await settled();
 await page.screenshot({path:path.join(root,'target/ui-events-1280-light.png'),fullPage:true});
 await auditLayout('events-1280-light');
 await captureVisual('events-1280-light');
 // Tablet: game tabs, one game at a time, still the horizontal timeline.
 await page.setViewportSize({width:768,height:1024});
 await page.waitForFunction(()=>document.getElementById('events-panel-genshin')?.getAttribute('role')==='tabpanel');
 assert.ok(await genshinTimeline.isVisible());assert.ok(await starrailEvents.isHidden());
 await fits('768px');
 await page.screenshot({path:path.join(root,'target/ui-events-768-light.png'),fullPage:true});
 await auditLayout('events-768-light');
 await captureVisual('events-768-light');
 // Phones: the timeline reads downwards, Now first, then announced items by start date.
 await page.setViewportSize({width:412,height:915});
 await genshinList.locator('li.event-card').first().waitFor();
 assert.ok(await genshinTimeline.isHidden(),'no horizontal timeline on a phone');
 assert.ok(await genshinList.evaluate(list=>list.getBoundingClientRect().width>200),'the list is shown');
 await fits('412px');
 await page.screenshot({path:path.join(root,'target/ui-events-412-light.png'),fullPage:true});
 await auditLayout('events-412-light');
 await captureVisual('events-412-light');
 await openMenu();await page.locator('#ahd-menu').getByRole('combobox',{name:'Theme',exact:true}).selectOption('dark');
 await page.waitForFunction(()=>document.documentElement.dataset.theme==='dark');
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});await settled();
 await page.setViewportSize({width:360,height:800});
 assert.deepEqual(await genshinList.locator('h3').allTextContents(),['Running now','Upcoming','Period unknown']);
 assert.equal(await genshinList.locator('section[data-phase=undated] li.event-card').count(),2);
 assert.equal(await genshinList.locator('section[data-phase=undated] .event-period').count(),0,'undated cards show no bare dash');
 assert.equal(await genshinList.locator('section[data-phase=upcoming] li.event-card').count(),3);
 const firstRunning=await genshinList.locator('section[data-phase=running] li.event-card').first().locator('.calendar-left .visually-hidden').textContent();
 assert.match(firstRunning,/left$/,'running items count down to their end');
 await fits('360px');
 await page.screenshot({path:path.join(root,'target/ui-events-360-dark.png'),fullPage:true});
 await auditLayout('events-360-dark');
 await captureVisual('events-360-dark');
 await page.locator('#events-tab-genshin').focus();await page.keyboard.press('ArrowRight');
 await starrailEvents.locator('li.event-card').first().waitFor();assert.ok(await genshinEvents.isHidden());
 assert.ok(await page.locator('#events-tab-starrail').evaluate(e=>e===document.activeElement),'keyboard focus follows the tab');
 // The game tab is shared with the dashboard.
 await page.locator('a.wordmark').click();await dashboard();
 assert.equal(await page.locator('#game-tab-starrail').getAttribute('aria-selected'),'true','the dashboard keeps the game chosen on the events page');
 await page.locator('#game-tab-genshin').click();
 await page.setViewportSize({width:1280,height:900});
 // Japanese copy, Back/Forward and a reload of /events.
 await page.goBack();await page.waitForURL(origin+'/events');await genshinTimeline.locator('tr.tl-row').first().waitFor();
 await openMenu();await page.locator('#ahd-menu').getByRole('combobox',{name:'Language',exact:true}).selectOption('ja');
 await page.waitForFunction(()=>document.documentElement.lang==='ja');
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});await settled();
 await page.getByRole('heading',{name:'イベント',exact:true,level:1}).waitFor();
 assert.deepEqual(await genshinTimeline.locator('tr.tl-lane th').allInnerTexts(),['祈願','イベント','期間不明']);
 assert.match(await genshinTimeline.locator('tr.tl-months th').first().innerText(),/^\d{1,2}月$/);
 await page.screenshot({path:path.join(root,'target/ui-events-1280-ja.png'),fullPage:true});
 await auditLayout('events-1280-ja');
 await captureVisual('events-1280-ja');
 await openMenu();await page.locator('#ahd-menu').getByRole('combobox',{name:'言語',exact:true}).selectOption('en');
 await page.waitForFunction(()=>document.documentElement.lang==='en');
 await page.keyboard.press('Escape');await page.locator('#ahd-menu[open]').waitFor({state:'hidden'});await settled();
 calendarMode=null;await page.reload();await idle();
 await page.getByRole('heading',{name:'Events',exact:true,level:1}).waitFor();
 await genshinTimeline.locator('tr.tl-row').nth(2).waitFor();
 assert.equal(await genshinTimeline.locator('tr.tl-row').count(),3,'a reload of /events loads the page again');
 assert.deepEqual(errors,[],'no browser errors on the events page');
 const beforeDashboard=calendarReads();
 await page.locator('a.wordmark').click();await dashboard();await page.locator('.resource strong').first().waitFor();
 assert.equal(calendarReads(),beforeDashboard,'the dashboard does not read calendars');
 // Only one game in use (the other game's UIDs are all hidden): that game's card alone on the
 // dashboard and the events page at every width, without game tabs or swipe, as a region
 // named by its title. The stored tab points at the hidden game and does not bring it back.
 stage='single game';
 await page.setViewportSize({width:360,height:800});await page.locator('#game-tab-starrail').click();await starrail.waitFor();
 const singleTouch=await context.newCDPSession(page);await singleTouch.send('Emulation.setTouchEmulationEnabled',{enabled:true,maxTouchPoints:5});
 const gameUids={genshin:[5,6],starrail:[7,8]};
 const gameReads=game=>gameUids[game].reduce((sum,n)=>sum+[...counts.entries()].filter(([key])=>key.startsWith('/api/v1/game-accounts/'+uid(n)+'/')).reduce((total,[,count])=>total+count,0),0);
 const singleGame=async(prefix,area,game,other,width)=>{
  stage=`single game: ${prefix} ${game} ${width}px`;
  await page.setViewportSize({width,height:800});await page.evaluate(()=>scrollTo(0,0));
  const panel=page.locator(`#${prefix}-panel-${game}`);await panel.waitFor();
  const look=()=>page.evaluate(({prefix,area,game,other})=>{
   const a=document.getElementById(area),panel=document.getElementById(`${prefix}-panel-${game}`),t=getComputedStyle(panel).transform,main=document.querySelector('main.container');
   return {panels:a.querySelectorAll(':scope>section').length,other:Boolean(document.getElementById(`${prefix}-panel-${other}`)),tablists:document.querySelectorAll('[role=tablist]').length,tabs:document.querySelectorAll(`[id^="${prefix}-tab-"]`).length,
    role:panel.getAttribute('role'),labelledby:panel.getAttribute('aria-labelledby'),label:document.getElementById(panel.getAttribute('aria-labelledby'))?.textContent.trim(),hidden:panel.hidden,tabindex:panel.getAttribute('tabindex'),selected:panel.dataset.selected,
    enabled:a.dataset.swipeEnabled,count:a.dataset.swipeCount,drag:a.dataset.swipeDrag??null,marks:a.querySelectorAll('[data-swipe-role]').length,shift:t==='none'?0:new DOMMatrixReadOnly(t).m41,
    width:panel.getBoundingClientRect().width,area:a.getBoundingClientRect().width,fits:main.scrollWidth<=main.clientWidth,scrollX};
  },{prefix,area,game,other});
  const before=await look();
  const name={genshin:'Genshin Impact',starrail:'Honkai: Star Rail'}[game];
  assert.deepEqual({panels:before.panels,other:before.other,tablists:before.tablists,tabs:before.tabs},{panels:1,other:false,tablists:0,tabs:0},`one ${game} panel without game tabs: ${JSON.stringify(before)}`);
  assert.deepEqual([before.role,before.labelledby,before.label,before.hidden,before.tabindex,before.selected],['region',`${prefix}-title-${game}`,name,false,'-1','true'],`the panel is a region named by its title: ${JSON.stringify(before)}`);
  assert.deepEqual([before.enabled,before.count],['false','1'],'no pager with one panel');
  // The dashboard card stops at 880px on wide screens; the events panel keeps the full width.
  assert.ok(before.fits&&Math.abs(before.width-(prefix==='game'?Math.min(before.area,880):before.area))<1,`the card width: ${JSON.stringify(before)}`);
  // A horizontal touch drag moves nothing and switches nothing.
  const title=await page.locator(`#${prefix}-title-${game}`).boundingBox(),url=page.url();
  await hold(singleTouch,{x:Math.round(width/2),y:Math.round(title.y+title.height/2)},-160);await page.waitForTimeout(80);
  const mid=await look();
  assert.ok(mid.drag===null&&mid.marks===0&&mid.shift===0&&mid.scrollX===0,`a horizontal drag does not move the only panel: ${JSON.stringify(mid)}`);
  await lift(singleTouch);await page.waitForTimeout(150);
  const after=await look();
  assert.ok(after.panels===1&&!after.other&&after.tablists===0&&after.shift===0&&!after.hidden&&page.url()===url,`the swipe switched nothing: ${JSON.stringify(after)}`);
  assert.deepEqual(errors,[],`no browser errors with ${game} alone (${prefix}, ${width}px)`);
  if(width===360||width===1280)for(const theme of ['dark','light']){
   await page.evaluate(theme=>{document.documentElement.dataset.singleShotTheme=document.documentElement.dataset.theme;document.documentElement.dataset.theme=theme;},theme);
   await page.screenshot({path:path.join(root,`target/ui-single-${game}-${prefix==='game'?'dashboard':'events'}-${width}-${theme}.png`),fullPage:true});
   await page.evaluate(()=>{document.documentElement.dataset.theme=document.documentElement.dataset.singleShotTheme;delete document.documentElement.dataset.singleShotTheme;});
  }
 };
 for(const [game,other] of [['genshin','starrail'],['starrail','genshin']]){
  accountsGame=game;const hiddenReads=gameReads(other);
  // Opening a page reloads the UID list.
  await menu('Events');await page.waitForURL(origin+'/events');
  await page.waitForFunction(other=>!document.getElementById(`events-panel-${other}`),other);
  for(const width of [360,412,768,1280])await singleGame('events','events-panels',game,other,width);
  await page.locator('a.wordmark').click();await dashboard();
  await page.waitForFunction(other=>!document.getElementById(`game-panel-${other}`),other);
  await page.locator(`#game-panel-${game} .resource strong`).first().waitFor();
  for(const width of [1280,768,412,360])await singleGame('game','game-panels',game,other,width);
  assert.equal(gameReads(other),hiddenReads,`nothing loads for the hidden ${other}`);
 }
 await singleTouch.send('Emulation.setTouchEmulationEnabled',{enabled:false});await singleTouch.detach();
 // Both games in use again: the tabs return with the stored tab (the hidden game's) in front.
 stage='single game: both again';
 accountsGame=null;await menu('Events');await page.waitForURL(origin+'/events');
 await page.locator('#events-tab-starrail[aria-selected=true]').waitFor();
 assert.equal(await page.locator('#events-panels').getAttribute('data-swipe-count'),'2');
 await page.locator('a.wordmark').click();await dashboard();
 await page.locator('#game-tab-starrail[aria-selected=true]').waitFor();await starrail.waitFor();assert.ok(await genshin.isHidden());
 assert.equal(await starrail.getAttribute('role'),'tabpanel');
 await page.locator('#game-tab-genshin').click();await genshin.waitFor();
 await page.setViewportSize({width:1280,height:900});await starrail.waitFor();
 assert.deepEqual(errors,[],'switching between one and two games raises no browser errors');
 stage='settings';
 await settings('link');
 const syncsBefore=counts.get('/api/v1/me/hoyolab/sync')||0;
 await button('Sync UIDs').click();await idle();
 await page.locator('.status.success').getByText('UIDs synced. Choose new UIDs to show under Games.',{exact:true}).waitFor();
 assert.equal(counts.get('/api/v1/me/hoyolab/sync'),syncsBefore+1);
 assert.equal(await page.title(),'Link – AHD','the tab names the page');
 // Removing the Cookie asks first; cancelling sends nothing.
 await button('Remove Cookie').click();
 const removeDialog=page.locator('#remove-cookie-dialog');
 await removeDialog.waitFor();
 assert.deepEqual(await removeDialog.locator('.actions button').allInnerTexts(),['Cancel','Remove Cookie']);
 assert.ok((await removeDialog.innerText()).includes('automatic claiming turns OFF'));
 await removeDialog.getByRole('button',{name:'Cancel',exact:true}).click();
 await removeDialog.waitFor({state:'detached'});
 assert.equal(counts.get('/api/v1/me/hoyolab/cookie'),1,'cancelled removal sends no request');
 await page.locator('#settings-tab-link[aria-selected=true]').waitFor();
 await page.locator('#settings-tab-uids').click();await idle();
 const visibleBox=page.locator('#account-visible-'+uid(5));
 assert.ok(await visibleBox.isChecked());
 failPatch=true;await visibleBox.click();await idle();
 await page.getByText('This feature is not available right now.',{exact:true}).waitFor();
 assert.ok(await visibleBox.isChecked(),'failed visibility PATCH resets the checkbox');
 failPatch=false;
 // Settings replaces the removed nav/schedule checkbox/input[type=time].
 await settings('bonus');
 assert.equal(await page.locator('.settings-tabs [role=tab]').count(),8);
 // Each tab has its own decorative icon and keeps its visible label and accessible name.
 const tabLooks=await page.locator('.settings-tabs [role=tab]').evaluateAll(tabs=>tabs.map(tab=>[tab.querySelectorAll('svg[aria-hidden=true]').length,tab.querySelector('svg path').getAttribute('d'),tab.innerText.trim().length>0,Boolean(tab.getAttribute('aria-label'))]));
 assert.ok(tabLooks.every(([icons,,label,name])=>icons===1&&label&&name),'every settings tab shows one icon beside its label');
 assert.equal(new Set(tabLooks.map(([,d])=>d)).size,8,'settings tab icons differ');
 assert.equal(await page.locator('#settings-panel').getAttribute('aria-labelledby'),'settings-tab-bonus');
 assert.equal(await page.locator('#settings-panel input[type=time]').count(),0);
 assert.equal(await page.locator('#settings-panel input[role=switch]').count(),2,'each game has its automatic claiming switch here too');
 assert.ok(await button('Save time').first().isDisabled(),'nothing to save before a change');
 assert.equal(await page.locator('#settings-panel hr.divider').count(),0,'cards, not dividers, separate the history');
 assert.ok(await page.locator('#settings-panel > .settings-grid').evaluate(grid=>{const [a,b,history]=grid.querySelectorAll(':scope > section.panel');const ra=a.getBoundingClientRect(),rb=b.getBoundingClientRect(),rh=history.getBoundingClientRect();return Math.abs(ra.top-rb.top)<1&&rb.left>ra.right&&rh.top>=ra.bottom&&Math.round(rh.width)===Math.round(grid.getBoundingClientRect().width);}),'the game cards share a row; the history spans it');
 assert.equal(await page.locator('#reward-hour-'+uid(20)+' option').count(),24);
 assert.equal(await page.locator('#reward-minute-'+uid(20)+' option').count(),60);
 assert.ok((await page.locator('.timezone').first().innerText()).includes('+09:00'));
 await page.locator('#reward-hour-'+uid(20)).selectOption('07');
 await page.locator('#reward-minute-'+uid(20)).selectOption('13');
 await page.locator('#reward-unsaved-'+uid(20)).getByText('The time change is not saved yet.',{exact:true}).waitFor();
 await button('Save time').first().click();await idle();
 assert.deepEqual(rewardPatches.at(-1),{id:uid(20),enabled:true,local_time:'07:13'});
 assert.equal(await page.locator('#reward-unsaved-'+uid(20)).count(),0,'saving clears the unsaved note');
 await page.locator('#reward-minute-'+uid(21)).selectOption('05');
 await button('Save time').nth(1).click();await idle();
 assert.deepEqual(rewardPatches.at(-1),{id:uid(21),enabled:false,local_time:'06:05'},'schedule preserves OFF too');
 // Discarding returns to the stored time without a request.
 const patchesBeforeDiscard=rewardPatches.length;
 await page.locator('#reward-hour-'+uid(21)).selectOption('09');
 await button('Discard change').click();
 assert.equal(await page.locator('#reward-hour-'+uid(21)).inputValue(),'06');
 assert.equal(rewardPatches.length,patchesBeforeDiscard);
 // The day change sits behind the claim time's (?), not in a standing line.
 assert.equal(await page.locator('#settings-panel .hint-fold').count(),0);
 await page.locator('#reward-day-'+uid(20)+'-button').click();
 assert.equal(await page.locator('#reward-day-note-'+uid(20)).innerText(),'The login bonus day changes at 01:00 server time. A time between 0:00 and 01:00 claims the previous day\'s bonus.');
 await page.keyboard.press('Escape');await page.locator('#reward-day-note-'+uid(20)).waitFor({state:'detached'});
 // The run history folds behind its title and run count (closed by default).
 const runFold=page.locator('details.fold[data-section="settings/rewards/history"]');
 assert.equal(await runFold.evaluate(e=>e.open),false,'the run history starts closed');
 assert.equal(await runFold.locator('summary .fold-count').innerText(),'('+rewardRuns.length+')','the header counts the runs');
 assert.ok(await page.locator('#history-game').isHidden(),'the filter waits inside the fold');
 await runFold.locator(':scope > summary').click();await page.locator('#history-game').waitFor();
 assert.equal(await page.evaluate(()=>localStorage.getItem('ahd-section:settings/rewards/history')),'open');
 // Settings show compact local times and localized errors, never raw ISO strings or codes.
 const iso=/\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/;
 const bonusText=await page.locator('#settings-panel').innerText();
 assert.doesNotMatch(bonusText,iso);assert.match(bonusText,/\d{2}\/\d{2} \d{2}:\d{2} JST/);
 assert.ok(bonusText.includes('HoYoLAB is temporarily unavailable')&&!bonusText.includes('http:503'),'run history maps error codes');
 assert.equal(await button('Run now').count(),0,'manual claiming lives in one dashboard control');
 await page.locator('#history-game').selectOption('starrail');
 await page.getByText('No runs returned for the last 5 days.',{exact:true}).waitFor();
 await page.locator('#history-game').selectOption('');
 assert.equal((await page.locator('#reward-run-state-'+uid(20)).innerText()).replace(/\s+/g,' '),'Last run: Never');
 assert.equal(await page.locator('#reward-run-state-'+uid(20)+' .status-mark').getAttribute('data-status'),'open');
 // Every history row leads with its status symbol and word, then the game mark and name.
 await page.locator('.history li .run-state').first().waitFor();
 assert.ok(await page.locator('.history li .run-state').evaluateAll(rows=>rows.length>0&&rows.every(row=>{const mark=row.querySelector(':scope > .status-mark');return mark&&mark.dataset.status&&mark.textContent.trim().length>0&&mark.querySelector('svg[aria-hidden=true]')&&row.querySelector('.icon-text svg[aria-hidden=true]');})),'history rows show a status symbol with its word');
 // One dashboard control claims every game still open today, then follows by GET only.
 await page.locator('a.wordmark').click();await dashboard();
 const claim=button('Claim now (login bonuses)');
 assert.equal(await page.title(),'Dashboard – AHD');
 // The skip link targets main, not the Dioxus root (#main), and moves focus there.
 assert.equal(await page.locator('a.skip-link').getAttribute('href'),'#content');
 assert.equal(await page.locator('[id=main]').count(),1,'only the Dioxus root uses #main');
 await page.locator('a.skip-link').focus();await page.keyboard.press('Enter');
 assert.ok(await page.locator('main#content').evaluate(e=>e===document.activeElement),'skip link focuses the page content');
 // Login bonus: the heading and the labels are read out only; symbols, the reward and the "Auto" switch are what shows.
 assert.equal(await genshin.getByRole('heading',{name:'Login bonus',exact:true,level:3}).count(),1);
 assert.equal((await genshin.locator('.award').evaluate(node=>node.textContent)).replace(/\s+/g,' ').trim(),'Next reward Primogem ×20');
 assert.equal((await genshin.locator('.bonus-today').evaluate(node=>node.textContent)).replace(/\s+/g,' ').trim(),'Today Not received');
 assert.equal(await genshin.locator('.bonus-today .status-mark').getAttribute('data-status'),'open');
 assert.equal(await genshin.locator('.bonus-day').innerText(),'Day 12 this month');
 assert.equal((await genshin.locator('.bonus-auto .switch').innerText()).trim(),'Auto');
 assert.equal(await genshin.getByRole('switch',{name:'Genshin Impact · Automatic claiming',exact:true}).count(),1);
 await page.waitForLoadState('networkidle');
 const settingsReads=counts.get('/api/v1/reward-settings');
 await claim.click();await idle();
 await page.getByText('Run accepted; queued, not completed.',{exact:true}).waitFor();
 assert.equal(counts.get('/api/v1/reward-settings/'+uid(21)+'/run')||0,0,'an already claimed game is not run');
 await page.locator('.claim-now').getByText('Checking automatically…',{exact:true}).waitFor();
 assert.ok(await claim.isDisabled());
 await page.locator('.live-region').getByText('Manual run finished: the login bonus was claimed.',{exact:true}).waitFor();
 // One read after the POST and two polls; the dashboard's minute refresh may add one more.
 const pollReads=counts.get('/api/v1/reward-settings')-settingsReads;
 assert.ok(pollReads>=3&&pollReads<=4,'one read after the POST, then two polls');
 assert.equal(counts.get('/api/v1/reward-settings/'+uid(20)+'/run'),1,'polling never re-sends the run');
 // Leaving the page stops a poll for a run that does not settle.
 runPlan=['queued'];
 await claim.click();await idle();
 await page.locator('.claim-now').getByText('Checking automatically…',{exact:true}).waitFor();
 await settings('link');
 const readsAfterLeave=counts.get('/api/v1/reward-settings');
 await page.waitForTimeout(4000);
 assert.equal(counts.get('/api/v1/reward-settings'),readsAfterLeave,'no polling after leaving the dashboard');
 assert.doesNotMatch(await page.locator('#settings-panel').innerText(),iso,'HoYoLAB link times are formatted');
 await page.locator('#settings-tab-uids').click();await idle();
 assert.doesNotMatch(await page.locator('#settings-panel').innerText(),iso,'UID detection times are formatted');
 assert.equal(counts.get('/api/v1/reward-settings/'+uid(20)+'/run'),2);
 rewardSettings[0].last_run={id:uid(30),state:'unknown',ended_at:null};
 await page.locator('a.wordmark').click();await dashboard();
 await page.locator('#claim-now-hint').getByText('The last outcome is unconfirmed, so it cannot run again. Check the run history.',{exact:true}).waitFor();
 assert.ok(await claim.isDisabled(),'unknown acknowledgement is not safe to retry');
 assert.equal(await claim.getAttribute('aria-describedby'),'claim-now-hint');
 await settings('bonus');
 await page.locator('#settings-tab-bonus').focus();await page.keyboard.press('End');
 await page.locator('#delete-password').waitFor();
 const deleteHeading=page.locator('#settings-panel section.danger-zone h3');
 assert.equal(await deleteHeading.innerText(),'Delete user','delete card keeps a visible heading');
 assert.ok((await deleteHeading.boundingBox()).height>=16,'delete card heading is not clipped');
 const consequences=await page.locator('#delete-consequences').innerText();
 assert.ok(consequences.includes('This cannot be undone')&&consequences.includes('signed out'),'deletion explains irreversibility and sign-out');
 await eyes(['delete-password']);
 await page.locator('#delete-confirmation').fill(user.username+' ');
 await page.locator('#delete-password').fill('wrong-synthetic-password');
 assert.ok(await button('Delete user').isDisabled());
 await page.locator('#delete-confirmation').fill(user.username);
 await button('Delete user').click();await idle();
 await page.getByText('The current password was not accepted. Please try again.',{exact:true}).waitFor();
 assert.equal(await page.locator('#login-username').count(),0,'wrong confirmation password probes and preserves session');
 await page.locator('#settings-tab-delete').focus();await page.keyboard.press('Home');
 await page.locator('#settings-tab-uids[aria-selected=true]').waitFor();
 await page.locator('#settings-tab-uids').focus();await page.keyboard.press('ArrowRight');
 await page.locator('#settings-tab-bonus[aria-selected=true]').waitFor();
 // Touch swipes on the settings panel switch tabs like a tap (selected tab, URL and
 // history follow), stop at either end, and never start on form controls or from mouse drags.
 await page.setViewportSize({width:375,height:812});
 // The narrow tab bar scrolls sideways; the selected tab is kept in view.
 const tabInView=key=>page.waitForFunction(key=>{const tab=document.getElementById('settings-tab-'+key).getBoundingClientRect(),bar=document.querySelector('.settings-tabs').getBoundingClientRect();return tab.left>=bar.left-1&&tab.right<=bar.right+1;},key,{timeout:3000}).catch(async error=>{console.error('tab not in view',key,await page.evaluate(key=>{const t=document.getElementById('settings-tab-'+key).getBoundingClientRect(),b=document.querySelector('.settings-tabs');const r=b.getBoundingClientRect();return JSON.stringify({t:[t.left,t.right],b:[r.left,r.right],scroll:b.scrollLeft,sw:b.scrollWidth,cw:b.clientWidth,url:location.pathname});},key));throw error;});
 const settingsTouch=await context.newCDPSession(page);await settingsTouch.send('Emulation.setTouchEmulationEnabled',{enabled:true,maxTouchPoints:1});
 const plainPoint=()=>page.evaluate(()=>{const panel=document.getElementById('settings-panel'),r=panel.getBoundingClientRect(),x=innerWidth/2;for(let y=Math.max(r.top,0)+8;y<Math.min(r.bottom,innerHeight)-8;y+=8){const e=document.elementFromPoint(x,y);if(e&&panel.contains(e)&&!e.closest('input,select,textarea,button,a,label,[role=slider],[data-swipe-ignore],.table-wrap'))return {x,y};}return null;});
 const settingsDrag=async(start,dx,dy=0)=>{await settingsTouch.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[start]});for(let i=1;i<=4;i++)await settingsTouch.send('Input.dispatchTouchEvent',{type:'touchMove',touchPoints:[{x:start.x+dx*i/4,y:start.y+dy*i/4}]});await settingsTouch.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]});await page.waitForFunction(()=>document.getElementById('settings-swipe')?.dataset.swipeDrag===undefined);};
 const swipeTo=async(dx,key,url)=>{const start=await plainPoint();assert.ok(start,'the settings panel has a plain area to swipe on');await settingsDrag(start,dx);await page.locator('#settings-tab-'+key+'[aria-selected=true]').waitFor();await idle();assert.equal(new URL(page.url()).pathname,url);assert.equal(await page.locator('#settings-panel').getAttribute('aria-labelledby'),'settings-tab-'+key);};
 const staysOn=async key=>{await page.waitForTimeout(300);assert.equal(await page.locator('#settings-tab-'+key).getAttribute('aria-selected'),'true');};
 const rewardWrites=()=>[...counts].filter(([p])=>p.startsWith('/api/v1/reward-settings/')).reduce((n,[,c])=>n+c,0);
 const writesBefore=rewardWrites();
 const toggle=page.locator('#settings-panel input[role=switch]').first();await toggle.scrollIntoViewIfNeeded();const toggleBox=await toggle.boundingBox();const toggled=await toggle.isChecked();
 await settingsDrag({x:toggleBox.x+toggleBox.width/2,y:toggleBox.y+toggleBox.height/2},-120);await staysOn('bonus');
 assert.equal(await toggle.isChecked(),toggled,'a drag across a switch neither switches tabs nor toggles it');assert.equal(rewardWrites(),writesBefore);
 await swipeTo(-120,'codes','/settings/codes');
 await swipeTo(-120,'link','/settings/link');
 await swipeTo(120,'codes','/settings/codes');
 await swipeTo(120,'bonus','/settings/bonus');
 await swipeTo(120,'uids','/settings/games');
 const first=await plainPoint();await settingsDrag(first,120);await staysOn('uids');
 await settingsDrag(first,30,200);await staysOn('uids');
 await page.mouse.move(first.x,first.y);await page.mouse.down();await page.mouse.move(first.x-150,first.y,{steps:5});await page.mouse.up();await staysOn('uids');
 await page.goBack();await page.locator('#settings-tab-bonus[aria-selected=true]').waitFor();await idle();
 await page.locator('#settings-tab-bonus').focus();await page.keyboard.press('End');await page.locator('#settings-tab-delete[aria-selected=true]').waitFor();await idle();
 await tabInView('delete');
 await settingsDrag(await plainPoint(),-120);await staysOn('delete');
 await swipeTo(120,'transfer','/settings/transfer');await tabInView('transfer');
 await page.reload();await page.locator('#settings-tab-transfer[aria-selected=true]').waitFor();await idle();await tabInView('transfer');
 await swipeTo(120,'notifications','/settings/notifications');
 await touchTap(settingsTouch,page.locator('#settings-tab-security'));await page.locator('#settings-tab-security[aria-selected=true]').waitFor();await idle();
 await oneTabLooksSelected('.settings-tabs','settings-tab-security','a tapped settings tab is the only one that looks selected');
 await swipeTo(-120,'notifications','/settings/notifications');
 if(!(await tabSelection('.settings-tabs')).hovered.includes('settings-tab-security')){const box=await page.locator('#settings-tab-security').boundingBox();await page.mouse.move(box.x+box.width/2,box.y+box.height/2);}
 assert.deepEqual((await tabSelection('.settings-tabs')).hovered,['settings-tab-security'],'the tapped settings tab still hovers');
 await oneTabLooksSelected('.settings-tabs','settings-tab-notifications','after tap then swipe one settings tab looks selected');
 // Touch screens (hover:none, as under the touch emulation) show the tapped, no longer selected tab like the other unselected ones.
 assert.ok(await page.evaluate(()=>matchMedia('(hover:none)').matches),'touch emulation reports a touch screen without hover');
 assert.deepEqual(...await page.evaluate(()=>['security','uids'].map(key=>{const style=getComputedStyle(document.getElementById('settings-tab-'+key));return [style.color,style.borderBottomColor];})),'the tapped tab keeps no hover look on a touch screen');
 await swipeTo(-120,'transfer','/settings/transfer');await swipeTo(120,'notifications','/settings/notifications');
 await oneTabLooksSelected('.settings-tabs','settings-tab-notifications','after repeated swipes one settings tab looks selected');
 await swipeTo(120,'security','/settings/security');
 await oneTabLooksSelected('.settings-tabs','settings-tab-security','swiping back onto the hovered settings tab');
 await page.locator('#settings-tab-security').focus();await page.keyboard.press('ArrowRight');await page.locator('#settings-tab-notifications[aria-selected=true]').waitFor();await idle();
 await oneTabLooksSelected('.settings-tabs','settings-tab-notifications','arrow keys after a swipe');
 assert.deepEqual(errors,[],'tapping and swiping settings tabs raises no browser errors');
 // Pager on the settings tabs: the neighbour tab is rendered as an inert preview (no id, no
 // focus, hidden from assistive technology) only while the pager moves, its data is read
 // once per settings visit, and the selected tab, URL and #settings-panel change only once
 // the swipe completes.
 pagerWrites.length=0;
 for(const width of [360,412]){
  await page.setViewportSize({width,height:800});
  await page.locator('.page-intro button').first().click();await dashboard();await menu('Settings');await page.locator('#settings-tab-uids[aria-selected=true]').waitFor();await idle();
  await page.locator('#settings-tab-codes').click();await page.locator('#settings-tab-codes[aria-selected=true]').waitFor();await idle();
  assert.equal(await page.locator('#settings-swipe>[data-swipe-preview]').count(),0,'no previews before the first drag');
  const linkReads=counts.get('/api/v1/me/hoyolab')||0,passkeys=counts.get('/api/v1/me/passkeys')||0;
  // Start on the loaded cards: the loading skeleton is replaced when the data arrives, and a
   // touch whose target leaves the page ends there.
   await page.locator('.codes-page .reward-card').first().waitFor();
   const start=await plainPoint();assert.ok(start,'the settings panel has a plain area to drag');
  await hold(settingsTouch,start,-120);await dragging('settings-swipe',-120);
  await page.waitForFunction(()=>document.querySelector('#settings-swipe>[data-swipe-role=peek]'));
  let mid=await pagerState('settings-swipe');
  assert.ok(mid.peek&&mid.peek.page==='3'&&mid.peek.visible&&mid.peek.text>0,`mid-drag the next settings tab is visible with content: ${JSON.stringify(mid)}`);
  assert.ok(mid.peek.inert&&mid.peek.hidden==='true'&&!mid.peek.focusable&&mid.peek.id==='','the settings neighbour is an inert preview without the panel id');
  assert.ok(Math.abs(mid.peek.left-mid.lead.left-(mid.width+16))<1.5,'the settings neighbour sits beside the panel');
  assert.deepEqual(mid.duplicateIds,[],'previews add no duplicate ids');
  assert.equal(await page.locator('#settings-panel').count(),1);assert.equal(await page.locator('#settings-panel').getAttribute('aria-labelledby'),'settings-tab-codes');
  assert.equal(new URL(page.url()).pathname,'/settings/codes','the URL does not change mid-drag');
  assert.equal(await page.locator('#settings-tab-codes').getAttribute('aria-selected'),'true','the settings tab bar does not react mid-drag');
  if(width===360)await shoot('settings-360');
  await lift(settingsTouch);await page.locator('#settings-tab-link[aria-selected=true]').waitFor();await pagerAtRest('settings-swipe');await idle();
  assert.equal(new URL(page.url()).pathname,'/settings/link');
  assert.deepEqual(await page.locator('#settings-panel').evaluate(e=>[e.dataset.swipePage,e.getAttribute('role'),e.getAttribute('aria-labelledby'),e.inert,e.hasAttribute('aria-hidden')]),['3','tabpanel','settings-tab-link',false,false],'the previewed tab became the selected panel');
  await oneTabLooksSelected('.settings-tabs','settings-tab-link','a completed settings pager swipe leaves one tab looking selected');
  await page.waitForFunction(()=>!document.querySelector('#settings-swipe>[data-swipe-preview]'));
  // The previewed tab was read once before the swipe and once by the visit itself.
  assert.equal((counts.get('/api/v1/me/hoyolab')||0)-linkReads,2,'the link preview and the visit each read the link once');
  // Short drags and cancelled touches snap back with nothing changed; the security preview
  // shown by both reads its data once per settings visit.
  const again=await plainPoint();
  await hold(settingsTouch,again,-30,0,8);await dragging('settings-swipe',-30);
  await page.waitForFunction(()=>document.querySelector('#settings-swipe>[data-swipe-role=peek][data-swipe-page="4"]')?.innerText.trim().length>0);
  await lift(settingsTouch);await pagerAtRest('settings-swipe');
  await hold(settingsTouch,again,-120);await dragging('settings-swipe',-120);await lift(settingsTouch,'touchCancel');await pagerAtRest('settings-swipe');
  await page.waitForFunction(()=>!document.querySelector('#settings-swipe>[data-swipe-preview]'));await page.waitForTimeout(200);
  assert.equal((counts.get('/api/v1/me/passkeys')||0)-passkeys,1,'the security preview reads the passkeys once');
  assert.equal(new URL(page.url()).pathname,'/settings/link','short and cancelled drags keep the tab');await oneTabLooksSelected('.settings-tabs','settings-tab-link','after snapping back');
  // The first tab resists without a neighbour.
  await page.locator('#settings-tab-uids').click();await page.locator('#settings-tab-uids[aria-selected=true]').waitFor();await idle();
  await hold(settingsTouch,await plainPoint(),120);await page.waitForFunction(()=>document.querySelector('#settings-swipe>[data-swipe-role=lead]'));await page.waitForTimeout(50);
  mid=await pagerState('settings-swipe');assert.ok(mid.lead.x>0&&mid.lead.x<56&&!mid.peek,`the first settings tab resists: ${JSON.stringify(mid)}`);
  await lift(settingsTouch);await pagerAtRest('settings-swipe');await staysOn('uids');
 }
 await page.setViewportSize({width:375,height:812});
 assert.deepEqual(pagerWrites,[],'settings pager drags send no writes');
 assert.deepEqual(errors,[],'pager drags on settings tabs raise no browser errors');
 await settingsTouch.send('Emulation.setTouchEmulationEnabled',{enabled:false});await settingsTouch.detach();
 await page.setViewportSize({width:1280,height:900});
 await page.locator('#settings-tab-security').click();await idle();
 // Side-by-side fields keep their controls on one line when only one of them has a hint.
 const pairBoxes=ids=>page.evaluate(ids=>ids.map(id=>{const r=document.getElementById(id).getBoundingClientRect();return {top:Math.round(r.top),height:Math.round(r.height)};}),ids);
 // The settings grid at 1280px: password, passkeys and sessions in three columns; the API
 // tokens (list and a two-field form) across the row.
 assert.deepEqual(await page.locator('#settings-panel > .settings-grid').evaluate(grid=>{
  const cards=[...grid.querySelectorAll(':scope > section.panel')].map(card=>card.getBoundingClientRect());
  return [getComputedStyle(grid).gridTemplateColumns.split(' ').length,cards.length,cards.slice(0,3).every(card=>Math.abs(card.top-cards[0].top)<1),Math.round(cards[3].width)===Math.round(grid.getBoundingClientRect().width)];
 }),[3,4,true,true]);
 assert.equal(await page.locator('#settings-panel .field-hint:not(.item-meta):not(.fold *):not(#new-password-hint)').count(),0,'only the new password expectation stays as a standing hint on the security tab');
 const [tokenName,tokenScope]=await pairBoxes(['api-token-name','api-token-scope']);
 assert.deepEqual(tokenScope,tokenName,`token scope select lines up with the name input: ${JSON.stringify({tokenScope,tokenName})}`);
 await eyes(['current-password','new-password','confirm-password']);
 await change('wrong-synthetic-password');
 await page.getByText('The current password was not accepted. Please try again.',{exact:true}).waitFor();
 assert.equal(await page.locator('#login-username').count(),0);
 // A client-side failure must be retranslated in place, without retrying the mutation.
 const passwordRequestsBeforeLanguage=counts.get('/api/v1/me/password');
 const passwordValidation='Use a matching new password of at least 12 characters. Ordinary changes also require your current password.';
 await button('Change password').click();await idle();
 await page.locator('.status.error').getByText(passwordValidation,{exact:true}).waitFor();
 assert.equal(await page.locator('.live-region').getAttribute('role'),'alert');
 assert.equal(await page.locator('.live-region').getAttribute('aria-live'),'assertive');
 assert.equal(await page.locator('.status.error .status-content > svg[aria-hidden=true]').count(),1,'error banner includes a leading icon');
 assert.equal(await page.locator('#current-password-error').innerText(),'Enter your current password.');
 assert.equal(await page.locator('#new-password-error').innerText(),'Enter a new password.');
 assert.ok(await page.locator('#current-password').evaluate(e=>e===document.activeElement),'focus moves to the first problem');
 // Preferences remask every mounted security field; navigation unmount clears them.
 for(const id of ['current-password','new-password','confirm-password']){
  await page.locator('#'+id).fill('synthetic-navigation-secret');
  await page.locator('button[aria-controls="'+id+'"]').click();
 }
 await openMenu();await drawer.getByRole('combobox',{name:'Language',exact:true}).selectOption('ja');
 await page.waitForFunction(()=>['current-password','new-password','confirm-password'].every(id=>document.getElementById(id)?.type==='password'));
 await page.locator('.status.error').getByText('新しいパスワードは12文字以上で確認欄と一致する必要があります。通常の変更には現在のパスワードも必要です。',{exact:true}).waitFor();
 assert.equal(await page.locator('.live-region').getAttribute('aria-live'),'assertive');
 assert.equal(await page.locator('#settings-tab-security').getAttribute('aria-label'),'セキュリティ');
 await page.setViewportSize({width:375,height:812});
 assert.equal(await page.locator('#settings-tab-security').innerText(),'セキュリティ','the tab keeps its name at mobile width');
 // Seven tabs may not fit: the bar scrolls on its own, labels stay whole and the selected tab stays in view.
 assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),'the tab bar never widens the page');
 assert.ok(await page.locator('.settings-tabs [role=tab]').evaluateAll(tabs=>tabs.every(tab=>tab.scrollWidth<=tab.clientWidth)),'tab labels are not clipped');
 await tabInView('security');
 await page.setViewportSize({width:1280,height:900});
 assert.equal(await page.locator('#settings-tab-security').getAttribute('aria-selected'),'true');
 assert.equal(await page.locator('#settings-panel').getAttribute('aria-labelledby'),'settings-tab-security');
 assert.equal(await page.locator('button[aria-controls="current-password"]').getAttribute('aria-label'),'パスワードを表示');
 await drawer.getByRole('combobox',{name:'言語',exact:true}).selectOption('en');await page.keyboard.press('Escape');
 await page.locator('.status.error').getByText(passwordValidation,{exact:true}).waitFor();
 assert.equal(await page.locator('#settings-tab-security').getAttribute('aria-label'),'Security');
 assert.equal(await page.locator('button[aria-controls="current-password"]').getAttribute('aria-label'),'Show password');
 assert.equal(counts.get('/api/v1/me/password'),passwordRequestsBeforeLanguage,'validation and language changes never resubmit passwords');
 for(const id of ['current-password','new-password','confirm-password'])assert.ok(await page.locator('#'+id).evaluate(e=>e.value!==''&&e.type==='password'),'language changes preserve input without revealing it');
 await page.locator('#settings-tab-uids').click();await page.locator('#settings-tab-security').click();await idle();
 for(const id of ['current-password','new-password','confirm-password'])assert.ok(await page.locator('#'+id).evaluate(e=>e.value===''&&e.type==='password'));
 const cdp=await context.newCDPSession(page);await cdp.send('WebAuthn.enable');
 await cdp.send('WebAuthn.addVirtualAuthenticator',{options:{protocol:'ctap2',transport:'internal',hasResidentKey:true,hasUserVerification:true,isUserVerified:true,automaticPresenceSimulation:true}});
 await page.locator('#passkey-label').fill('Synthetic browser key');await button('Register passkey').click();await idle();
 await page.getByText('Synthetic browser key',{exact:true}).waitFor();
 assert.equal(await page.locator('details.fold[data-section="settings/security/passkeys"]').count(),0,'a short passkey list stays open');
 // A page load still in flight when an action starts must land: actions reserve
 // the UI without invalidating the session's loads.
 await page.goto(origin+'/settings/games');await page.locator('#settings-tab-uids[aria-selected=true]').waitFor();await idle();
 passkeyHold=new Promise(resolve=>{releasePasskeys=resolve;});
 const passkeyRead=page.waitForRequest(origin+'/api/v1/me/passkeys');
 await page.locator('#settings-tab-security').click();await passkeyRead;
 // While the list loads, rows in its shape stand in for it; the loading sentence stays for readers.
 const passkeySkeleton=page.locator('.skeleton[role=status]').filter({hasText:'Loading passkeys…'});
 await passkeySkeleton.waitFor({state:'attached'});
 assert.deepEqual(await passkeySkeleton.evaluate(e=>[e.querySelector('.visually-hidden').textContent,e.querySelectorAll('.skeleton-row[aria-hidden=true]').length,[...e.querySelectorAll('.skeleton-row')].every(row=>row.getBoundingClientRect().height>=40)]),['Loading passkeys…',2,true]);
 assert.equal(await page.getByText('No passkeys registered.',{exact:true}).count(),0,'an unloaded list is not reported as empty');
 await change('wrong-synthetic-password');
 await page.getByText('The current password was not accepted. Please try again.',{exact:true}).waitFor();
 releasePasskeys();passkeyHold=null;
 await page.getByText('Synthetic browser key',{exact:true}).waitFor();
 assert.doesNotMatch(await page.locator('#settings-panel').innerText(),/\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/,'passkey dates are formatted');
 // A never-used passkey says so with the open circle, not with a check.
 assert.deepEqual(await page.locator('.item-list li').filter({hasText:'Synthetic browser key'}).locator('.item-meta .status-mark').evaluateAll(marks=>marks.map(mark=>[mark.dataset.status,mark.textContent])),[['open','Last used Never']]);
 // A failed list load is one line led by the failure symbol, with the means to try again.
 passkeyFail=true;await page.locator('#settings-tab-uids').click();await page.locator('#settings-tab-security').click();
 const loadError=page.locator('.load-error[role=alert]');await loadError.waitFor();await idle();
 assert.deepEqual(await loadError.evaluate(e=>[e.dataset.status,e.querySelectorAll(':scope > svg[aria-hidden=true]').length,e.querySelector(':scope > span').textContent.length>0]),['failed',1,true]);
 passkeyFail=false;await loadError.getByRole('button',{name:'Try again',exact:true}).click();await idle();
 await page.getByText('Synthetic browser key',{exact:true}).waitFor();assert.equal(await page.locator('.load-error').count(),0);
 assert.ok((await page.locator('#settings-panel').innerText()).includes('Last used Never'));
 // Renaming goes through a dialog and keeps the key.
 await page.getByRole('button',{name:'Rename passkey “Synthetic browser key”',exact:true}).click();
 await page.locator('#passkey-rename-input').fill('Desk laptop');
 await page.locator('#passkey-rename-dialog').getByRole('button',{name:'Rename',exact:true}).click();await idle();
 await page.locator('.status.success').getByText('Passkey renamed.',{exact:true}).waitFor();
 await page.getByText('Desk laptop',{exact:true}).waitFor();
 passkeys[0].label='Synthetic browser key';
 await page.locator('#settings-tab-uids').click();await page.locator('#settings-tab-security').click();await idle();
 await page.getByText('Synthetic browser key',{exact:true}).waitFor();
 // Sessions: this browser is marked; another can be signed out alone, or all others at once.
 const sessionList=page.locator('.sessions');
 // The list folds behind its count (closed by default); the lifetime stays visible.
 const sessionFold=page.locator('details.fold[data-section="settings/security/sessions"]');
 assert.equal(await sessionFold.evaluate(e=>e.open),false,'the session list starts folded');
 assert.equal(await sessionFold.locator('summary .fold-count').innerText(),'(3)');
 await sessionFold.locator(':scope > summary').click();
 await sessionList.getByText('Chrome · Windows',{exact:true}).waitFor();
 assert.equal(await sessionList.locator('li').count(),3);
 assert.ok((await sessionList.locator('li').first().innerText()).includes('This browser'));
 assert.equal(await sessionList.locator('li').first().getByRole('button').count(),0,'the current session signs out from the menu');
 await page.getByRole('button',{name:'Sign out the Safari · iOS session',exact:true}).click();
 const sessionDialog=page.locator('#session-revoke-dialog-'+uid(51));
 await sessionDialog.waitFor();
 assert.deepEqual(await sessionDialog.locator('.actions button').allInnerTexts(),['Cancel','Sign out']);
 await sessionDialog.getByRole('button',{name:'Cancel',exact:true}).click();
 await sessionDialog.waitFor({state:'detached'});
 assert.equal(await sessionList.locator('li').count(),3,'cancelled sign-out keeps the session');
 await page.getByRole('button',{name:'Sign out the Safari · iOS session',exact:true}).click();await sessionDialog.waitFor();
 await sessionDialog.getByRole('button',{name:'Sign out',exact:true}).click();await idle();
 await page.locator('.status.success').getByText('The session is signed out.',{exact:true}).waitFor();
 assert.equal(await page.locator('.live-region').getAttribute('role'),'status');
 assert.equal(await page.locator('.status.success .status-content > svg[aria-hidden=true]').count(),1,'success banner includes a leading icon');
 assert.equal(await sessionList.locator('li').count(),2);
 await button('Sign out all other sessions').click();
 assert.ok((await page.locator('#sessions-revoke-dialog').innerText()).includes('1 session(s)'));
 await page.locator('#sessions-revoke-dialog').getByRole('button',{name:'Sign out all other sessions',exact:true}).click();await idle();
 await page.locator('.status.success').getByText('Other sessions are signed out.',{exact:true}).waitFor();
 assert.equal(await sessionList.locator('li').count(),1);
 assert.equal(await button('Sign out all other sessions').count(),0);
 // API tokens: the plaintext appears once in a dialog and leaves the page with it.
 await page.getByText('No API tokens issued.',{exact:true}).waitFor();
 await button('Issue token').click();
 await page.locator('#api-token-name-error').waitFor();
 assert.equal(await page.locator('#api-token-name').getAttribute('aria-invalid'),'true');
 await page.locator('#api-token-name').fill('Stream Deck');
 await page.locator('#api-token-scope').selectOption('run');
 await button('Issue token').click();await idle();
 const issuedToken=page.locator('#api-token-issued[open]');await issuedToken.waitFor();
 assert.equal(await page.locator('#api-token-secret').innerText(),'ahd_'+'5'.repeat(64));
 assert.ok((await issuedToken.innerText()).includes('It cannot be shown again'));
 await issuedToken.getByRole('button',{name:'Close',exact:true}).last().click();
 assert.equal(await page.locator('#api-token-secret').count(),0);
 assert.ok(!(await page.content()).includes('5'.repeat(64)),'the plaintext leaves the DOM with the dialog');
 const tokenFold=page.locator('details.fold[data-section="settings/security/api-tokens"]');await tokenFold.waitFor({state:'attached'});
 assert.deepEqual(await tokenFold.evaluate(e=>[e.open,e.querySelector('summary .fold-count').textContent]),[false,'(1)'],'the token list folds behind its count');
 await tokenFold.locator(':scope > summary').click();
 await page.locator('#settings-panel').getByText('Stream Deck',{exact:true}).waitFor();
 assert.ok((await page.locator('#settings-panel').innerText()).includes('Read and manual claim'));
 assert.equal(await page.locator('#api-token-name').inputValue(),'','the name field clears after issuing');
 await page.getByRole('button',{name:'Revoke API token “Stream Deck”',exact:true}).click();
 const revokeToken=page.locator('#api-token-revoke-dialog[open]');await revokeToken.waitFor();
 assert.ok((await revokeToken.innerText()).includes('Tools using this token will lose access.'));
 await revokeToken.getByRole('button',{name:'Revoke',exact:true}).click();await idle();
 await page.locator('.status.success').getByText('API token revoked.',{exact:true}).waitFor();
 await page.getByText('No API tokens issued.',{exact:true}).waitFor();
 // Deleting a passkey needs confirmation; Cancel and Escape keep it and return focus.
 const deletePasskey=page.getByRole('button',{name:'Delete passkey “Synthetic browser key”',exact:true});
 const passkeyDialog=page.locator('#passkey-delete-dialog');
 await deletePasskey.click();await page.locator('#passkey-delete-dialog[open]').waitFor();
 assert.ok((await passkeyDialog.innerText()).includes('You will no longer be able to sign in with it.'));
 assert.ok(await passkeyDialog.evaluate(e=>e.matches(':modal')));
 await passkeyDialog.getByRole('button',{name:'Cancel',exact:true}).click();
 await page.locator('#passkey-delete-dialog').waitFor({state:'detached'});
 assert.ok(await deletePasskey.evaluate(e=>e===document.activeElement),'focus returns to the delete button');
 await deletePasskey.click();await page.locator('#passkey-delete-dialog[open]').waitFor();
 await page.keyboard.press('Escape');await page.locator('#passkey-delete-dialog').waitFor({state:'detached'});
 assert.equal(passkeyDeletes,0,'cancelled confirmations send nothing');
 await page.getByText('Synthetic browser key',{exact:true}).waitFor();
 await deletePasskey.click();
 await passkeyDialog.getByRole('button',{name:'Delete',exact:true}).click();await idle();
 await page.locator('.status.success').getByText('Passkey deleted.',{exact:true}).waitFor();
 await page.getByText('No passkeys registered.',{exact:true}).waitFor();
 assert.equal(passkeyDeletes,1);
 stage='admin';
 // Admin generated credentials: entropy failure and API failure never reveal a candidate.
 await menu('Administration');
 // Redemption codes: the server-wide switch keeps the stored interval; the interval saves on its own.
 const adminCodesCard=page.locator('section.admin-codes');
 await adminCodesCard.locator('#admin-codes-enabled').waitFor({state:'attached'});
 // The source has never been fetched: a dedicated sentence and "None yet", never "Not fetched".
 assert.equal((await adminCodesCard.locator('.warning-line').innerText()).replace(/\s+/g,' ').trim(),'The source has never been fetched (2 failed attempts). Users get no codes until it is.');
 // What the switch and the interval do sits behind their (?), not in standing lines.
 assert.equal(await adminCodesCard.locator('.field-hint').count(),0);
 assert.deepEqual(await adminCodesCard.locator('.help-button').evaluateAll(buttons=>buttons.map(b=>b.getAttribute('aria-label'))),['Help: Redemption codes','Help: Fetch interval']);
 const lastSuccess=adminCodesCard.locator('.metric').filter({has:page.locator('dt',{hasText:'Last success'})}).locator('dd .status-mark');
 assert.deepEqual(await lastSuccess.evaluate(mark=>[mark.dataset.status,mark.textContent.trim()]),['warn','None yet']);
 assert.equal(await page.locator('#admin-codes-interval option[value="1"]').textContent(),'1 hour','one hour reads in the singular');
 assert.ok(await page.locator('#admin-codes-enabled').isChecked());
 assert.equal(await page.locator('#admin-codes-interval').inputValue(),'3');
 assert.deepEqual(await page.locator('#admin-codes-interval option').evaluateAll(options=>options.map(option=>option.value)),['1','2','3','6','12','24']);
 assert.ok((await adminCodesCard.innerText()).includes('hoyo-codes.seria.moe'));
 await page.locator('#admin-codes-interval').selectOption('6');
 await adminCodesCard.locator('label.switch').click();await page.locator('.status.success').getByText('Redemption code settings saved.',{exact:true}).waitFor();await idle();
 assert.deepEqual(adminCodeSaves.at(-1),{enabled:false,interval_minutes:180},'the switch keeps the stored interval');
 await page.locator('#admin-codes-stopped').waitFor();
 assert.equal(await page.locator('#admin-codes-enabled').isChecked(),false);
 await page.locator('#admin-codes-interval').selectOption('6');await page.locator('#admin-codes-save').click();await idle();
 assert.deepEqual(adminCodeSaves.at(-1),{enabled:false,interval_minutes:360});
 await adminCodesCard.locator('label.switch').click();await page.locator('#admin-codes-stopped').waitFor({state:'detached'});await idle();
 assert.deepEqual(adminCodeSaves.at(-1),{enabled:true,interval_minutes:360});
 adminCodes={...adminCodes,last_success_at:hoursAgo(13),consecutive_failures:1,last_error:'timeout'};
 await page.reload();await adminCodesCard.locator('.warning-line').filter({hasText:'The latest fetch from the source failed'}).waitFor();await idle();
 assert.equal(await lastSuccess.evaluate(mark=>mark.dataset.status),'warn');
 assert.ok(!(await adminCodesCard.innerText()).includes('None yet'));
 adminCodes={...adminCodes,last_success_at:hoursAgo(1),consecutive_failures:0,last_error:null};
 assert.equal(await button('Load logs').count(),0,'no permanently disabled log section without an endpoint');
 assert.equal(await page.getByRole('heading',{name:'Logs',exact:true}).count(),0);
 assert.equal(await page.locator('[data-slot=card]').first().evaluate(e=>getComputedStyle(e).backgroundColor),'rgb(24, 23, 29)','AHD card skin does not depend on hashed module class names');
 assert.equal(await page.locator('input[autocomplete=new-password]').count(),0,'no administrator-entered temporary password form');
 // The user table and the audit log fold behind their counts (closed by default); the
 // attention count stays in the user header. The short cards share a row at 1280px.
 const usersFold=page.locator('details.fold[data-section="admin/users"]'),auditFold=page.locator('details.fold[data-section="admin/audit"]');
 await usersFold.waitFor({state:'attached'});await auditFold.waitFor({state:'attached'});
 assert.deepEqual(await usersFold.evaluate(e=>[e.open,e.querySelector('.fold-count').textContent,e.querySelector('.fold-aside')?.textContent]),[false,'('+(3+createdUsers.length)+')','Needs attention 1']);
 assert.equal(await auditFold.evaluate(e=>e.open),false);
 assert.deepEqual(await page.locator('main .settings-grid').evaluate(grid=>{
  const cards=[...grid.children].filter(card=>card.matches('[data-slot=card], section.panel')).map(card=>card.getBoundingClientRect());
  return [getComputedStyle(grid).gridTemplateColumns.split(' ').length,cards.length,Math.round(cards[0].width)===Math.round(grid.getBoundingClientRect().width),cards.slice(2).every(card=>Math.abs(card.top-cards[2].top)<1)];
 }),[3,5,true,true]);
 await usersFold.locator(':scope > summary').click();await auditFold.locator(':scope > summary').click();
 const ownRow=page.getByRole('row').filter({has:page.getByRole('rowheader',{name:new RegExp('^'+user.username)})});
 // Linkage health, last sign-in and the audit log are visible; search narrows the table.
 const otherRowEarly=page.getByRole('row').filter({has:page.getByRole('rowheader',{name:new RegExp('^'+other.username)})});
 assert.ok((await otherRowEarly.innerText()).includes('Verified')&&(await otherRowEarly.innerText()).includes('Auto-claim 2'));
 assert.ok((await otherRowEarly.innerText()).includes('Never'));
 // Per-user link health: the failed run shows its localized reason, never the raw code.
 const otherLink=otherRowEarly.locator('td.admin-link');
 const linkText=(await otherLink.innerText()).replace(/\s+/g," ");
 for(const part of ['Needs attention','Status fetched ','Failed · Genshin Impact','Success · Honkai: Star Rail','Could not reach HoYoLAB','Auto'])assert.ok(linkText.includes(part),part+' in '+linkText);
 assert.ok(!/\bnetwork\b/.test(linkText),'raw error code stays out of the table');
 assert.equal(await otherLink.locator('.run-state.error .status-mark[data-status=failed]').innerText(),'Failed');
 assert.equal(await otherLink.locator('.run-state.success .status-mark[data-status=done]').innerText(),'Success');
 // State, link state and attention are a symbol with its word; each game's line carries the game mark.
 assert.deepEqual(await otherRowEarly.locator('td:nth-child(2) .status-mark.badge').evaluateAll(marks=>marks.map(mark=>[mark.dataset.status,mark.textContent,mark.querySelectorAll('svg[aria-hidden=true]').length])),[['off','Inactive',1]]);
 assert.deepEqual(await ownRow.locator('td:nth-child(2) .status-mark.badge').evaluateAll(marks=>marks.map(mark=>[mark.dataset.status,mark.textContent])),[['done','Active']]);
 assert.deepEqual(await otherLink.locator(':scope > .status-mark').evaluateAll(marks=>marks.map(mark=>[mark.dataset.status,mark.textContent])),[['done','Verified'],['warn','Needs attention']]);
 assert.equal(await ownRow.locator('td.admin-link > .status-mark').getAttribute('data-status'),'open','an unlinked user is not shown as verified');
 assert.equal(await otherLink.locator('.health-line svg[aria-hidden=true]').count(),4,'a status symbol and a game mark per game');
 assert.ok(await ownRow.locator('th .role-chip').evaluateAll(chips=>chips.length>0&&chips.every(chip=>chip.querySelectorAll('svg[aria-hidden=true]').length===1&&chip.textContent.trim().length>0)),'the chips under a name carry an icon beside their words');
 assert.equal(await ownRow.locator('td.admin-link .run-state').count(),0,'users without a link show no health lines');
 // Health lines break between parts, never inside "Auto" or a date; the two-by-two actions leave the link column room.
 assert.equal(await otherLink.locator('.health-line > *').evaluateAll(parts=>parts.filter(part=>getComputedStyle(part).display!=='inline-block').length),0);
 assert.ok(await otherLink.locator('.health-line').evaluateAll(lines=>lines.every(line=>[...line.children].every(part=>part.getBoundingClientRect().height<2*parseFloat(getComputedStyle(part).fontSize)))),'no part of a health line is split across lines');
 assert.ok((await otherLink.boundingBox()).width>=280,'the link column stays readable at 1280px');
 assert.equal(await otherRowEarly.locator('.admin-user-actions button').evaluateAll(buttons=>new Set(buttons.map(button=>Math.round(button.getBoundingClientRect().y))).size),2,'actions form two rows');
 assert.equal(await ownRow.getByText('Needs attention',{exact:true}).count(),0);
 const attentionOnly=page.getByLabel('Only users who need attention (1)',{exact:true});
 await attentionOnly.focus();await page.keyboard.press('Space');
 assert.ok(await attentionOnly.isChecked(),'the filter is keyboard operable');
 assert.equal(await page.locator('.admin-users tbody tr').count(),1);
 assert.ok((await page.locator('.admin-users tbody th').innerText()).startsWith(other.username));
 await page.locator('#admin-search').fill(user.username);
 await page.getByText('No matching users',{exact:true}).waitFor();
 await auditLayout('admin-empty-search-1280');
 await page.locator('#admin-search').fill('');
 await attentionOnly.uncheck();
 assert.ok((await page.locator('.admin-users tbody tr').count())>=3);
 const audit=page.getByRole('table').filter({hasText:'User created'});
 assert.ok((await audit.innerText()).includes('System')&&(await audit.innerText()).includes('Deleted user'));
 assert.ok((await audit.innerText()).includes('Sign-in failed')&&!(await audit.innerText()).includes('Other action'),'failed sign-ins have their own label');
 // Card titles are section headings below the page heading.
 for(const name of ['Create user','Manage users','Audit log'])assert.equal(await page.getByRole('heading',{name,exact:true,level:2}).count(),1,name);
 assert.equal(await page.locator('#admin-search').evaluate(e=>getComputedStyle(e).backgroundColor),await page.locator('#admin-create-username').evaluate(e=>getComputedStyle(e).backgroundColor),'search input uses the text field look');
 assert.ok((await page.locator('#admin-search').boundingBox()).height>=48);
 assert.ok((await page.locator('label.checkbox-row[for="admin-attention-only"]').boundingBox()).height>=48,'admin attention filter row is a 48px label target');
 await page.locator('#admin-search').fill(other.username);
 assert.equal(await page.locator('.admin-users tbody tr').count(),1);
 await page.locator('#admin-search').fill('');
 assert.equal(await ownRow.getByRole('button',{name:'Remove admin',exact:true}).count()+await ownRow.getByRole('button',{name:'Make admin',exact:true}).count(),1);
 assert.equal(await ownRow.getByRole('button',{name:/admin$/}).getAttribute('aria-disabled'),'true','an administrator cannot change their own role');
 assert.equal(await page.getByRole('table',{name:'Manage users',exact:true}).count(),1);
 const actionColumns=await page.locator('.admin-user-actions').evaluateAll(rows=>rows.map(row=>[...row.querySelectorAll('button')].map(button=>Math.round(button.getBoundingClientRect().x))));
 assert.deepEqual(actionColumns[0],actionColumns[1],'all lifecycle action columns align despite different password labels');
 const buttonHeights=await page.locator('.admin-user-actions button').evaluateAll(buttons=>buttons.map(button=>Math.round(button.getBoundingClientRect().height)));
 assert.equal(new Set(buttonHeights).size,1,'action labels do not wrap and change row button heights');
 // The four actions are 48px icon buttons: named for assistive technology, with the name as a tooltip on hover and keyboard focus.
 const actionLooks=await ownRow.locator('.admin-user-actions .icon-action').evaluateAll(actions=>actions.map(action=>{const b=action.querySelector('button'),tip=action.querySelector('.tip'),r=b.getBoundingClientRect();return [b.getAttribute('aria-label'),tip.textContent,tip.getAttribute('aria-hidden'),b.textContent,b.querySelectorAll('svg[aria-hidden=true]').length,Math.round(r.width),Math.round(r.height),getComputedStyle(tip).visibility];}));
 assert.deepEqual(actionLooks,[['Change password','Change password','true','',1,48,48,'hidden'],['Disable','Disable','true','',1,48,48,'hidden'],['Remove admin','Remove admin','true','',1,48,48,'hidden'],['Delete user','Delete user','true','',1,48,48,'hidden']]);
 const tipShown=async name=>{const tip=await ownRow.locator('.icon-action').filter({has:page.getByRole('button',{name,exact:true})}).locator('.tip').elementHandle();await page.waitForFunction(tip=>{const s=getComputedStyle(tip),t=tip.getBoundingClientRect(),w=tip.closest('.table-wrap').getBoundingClientRect();return s.visibility==='visible'&&s.opacity==='1'&&t.top>=w.top&&t.left>=w.left&&t.right<=w.right+1;},tip);return true;};
 await ownRow.getByRole('button',{name:'Change password',exact:true}).focus();
 assert.ok(await tipShown('Change password'),'keyboard focus shows the tooltip inside the table region');
 await page.keyboard.press('Escape');
 const changeAction=ownRow.locator('.icon-action').filter({has:page.getByRole('button',{name:'Change password',exact:true})});
 assert.equal(await changeAction.getAttribute('data-dismissed'),'true','Escape dismisses the tooltip');
 const changeTip=await changeAction.locator('.tip').elementHandle();
 await page.waitForFunction(tip=>{const s=getComputedStyle(tip);return s.visibility==='hidden'&&s.opacity==='0';},changeTip);
 assert.ok(await ownRow.getByRole('button',{name:'Change password',exact:true}).evaluate(e=>e===document.activeElement),'Escape keeps focus on the button');
 await ownRow.locator('.icon-action').filter({has:page.getByRole('button',{name:'Delete user',exact:true})}).hover();
 assert.ok(await tipShown('Delete user'),'hovering an unavailable action still names it');
 await ownRow.locator('.icon-action').filter({has:page.getByRole('button',{name:'Delete user',exact:true})}).locator('.tip').hover();
 assert.ok(await tipShown('Delete user'),'tooltip remains visible when hovered');
 await ownRow.getByRole('button',{name:'Delete user',exact:true}).focus();
 assert.ok(await tipShown('Delete user'),'keyboard focus reaches unavailable actions and reveals the tooltip');
 await page.mouse.move(0,0);await page.evaluate(()=>document.activeElement.blur());
 assert.equal(await page.getByText('The last active administrator cannot be disabled or deleted.',{exact:true}).count(),0,'protection warning is not permanent UI');
 assert.equal(await ownRow.getByRole('button',{name:'Disable',exact:true}).getAttribute('aria-disabled'),'true');
 assert.equal(await ownRow.getByRole('button',{name:'Delete user',exact:true}).getAttribute('aria-disabled'),'true');
 // Disabled actions drop the fill and use a dashed outline in both themes.
 const peerRow=page.getByRole('row').filter({has:page.getByRole('rowheader',{name:new RegExp('^'+other.username)})});
 const look=locator=>locator.evaluate(e=>{const s=getComputedStyle(e);return {background:s.backgroundColor,border:s.borderTopStyle,color:s.color};});
 for(const theme of ['dark','light']){
  await page.evaluate(theme=>document.documentElement.setAttribute('data-theme',theme),theme);
  const disabled=await look(ownRow.getByRole('button',{name:'Delete user',exact:true})),enabled=await look(peerRow.getByRole('button',{name:'Delete user',exact:true}));
  assert.deepEqual([disabled.background,disabled.border],['rgba(0, 0, 0, 0)','dashed'],theme+' disabled delete');
  assert.equal(enabled.border,'solid',theme+' enabled delete');
  assert.notEqual(enabled.background,'rgba(0, 0, 0, 0)',theme+' enabled delete keeps its fill');
  assert.notEqual(disabled.color,enabled.color,theme+' disabled text is muted');
  const waitLook=async(locator,expected,message)=>{const handle=await locator.elementHandle();try{await page.waitForFunction(([e,exp])=>{const s=getComputedStyle(e);return Object.entries(exp).every(([k,v])=>s[k]===v);},[handle,expected],{timeout:3000});}catch(err){const actual=await locator.evaluate(e=>{const s=getComputedStyle(e);return {backgroundColor:s.backgroundColor,color:s.color,borderTopColor:s.borderTopColor};});throw new Error(`${message}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);}finally{await handle.dispose();}};
  const peerDelete=peerRow.getByRole('button',{name:'Delete user',exact:true});
  await peerDelete.hover();
  await waitLook(peerDelete,theme==='dark'?{backgroundColor:'rgb(67, 38, 54)',color:'rgb(255, 178, 189)'}:{backgroundColor:'rgb(248, 213, 223)',color:'rgb(164, 42, 70)'},theme+' destructive hover uses AHD tokens');
  const peerDisable=peerRow.getByRole('button',{name:'Re-enable',exact:true});
  await peerDisable.hover();
  await waitLook(peerDisable,{backgroundColor:theme==='dark'?'rgb(49, 43, 62)':'rgb(228, 224, 235)'},theme+' secondary hover uses AHD surface');
  await page.mouse.move(0,0);
 }
 await page.evaluate(()=>document.documentElement.setAttribute('data-theme','dark'));
 assert.equal(await ownRow.getByRole('button',{name:'Reissue password',exact:true}).count(),0,'self-reissue would revoke the only session able to receive the generated secret');
 await ownRow.getByRole('button',{name:'Change password',exact:true}).click();await page.locator('#current-password').waitFor();
 assert.equal(counts.get('/api/v1/admin/users/'+user.id+'/temporary-password')||0,0,'own password uses the ordinary confirmation flow');
 secondAdmin.active=false;
 await menu('Administration');
 await ownRow.getByRole('button',{name:'Delete user',exact:true}).click();
 await page.getByText('The last active administrator cannot be disabled or deleted.',{exact:true}).waitFor();
 assert.equal(await page.locator('#admin-delete-'+user.id+'[open]').count(),0,'last-admin attempt shows feedback, not a delete dialog');
 assert.equal(counts.get('/api/v1/admin/users/'+user.id)||0,0,'last-admin attempt sends no lifecycle request');
 secondAdmin.active=true;
 await menu('Settings');await menu('Administration');
 await page.screenshot({path:path.join(root,'target/ui-admin-desktop.png'),fullPage:true});
 await auditLayout('admin-1280');
 await captureVisual('admin-1280');
 await page.setViewportSize({width:390,height:844});
 assert.ok(await page.locator('main.container').evaluate(e=>e.scrollWidth<=e.clientWidth),'admin table scrolls within its wrapper on mobile');
 const tableFit=await page.locator('.admin-users').evaluate(wrap=>{const left=wrap.getBoundingClientRect().left;return {scrolls:wrap.scrollWidth>wrap.clientWidth,clipped:[...wrap.querySelectorAll('button')].filter(b=>{const r=b.getBoundingClientRect();return r.left-left<0||r.right-left>wrap.scrollWidth||b.scrollWidth>b.clientWidth;}).length,names:[...wrap.querySelectorAll('tbody th')].map(th=>th.getBoundingClientRect().width/parseFloat(getComputedStyle(th).fontSize))};});
 assert.ok(tableFit.scrolls,'narrow admin table scrolls horizontally');
 assert.equal(tableFit.clipped,0,'admin actions lie fully inside the scrollable width');
 assert.ok(tableFit.names.every(width=>width>=8),'user names keep a readable column instead of one character per line');
 await page.screenshot({path:path.join(root,'target/ui-admin-mobile.png'),fullPage:true});
 await auditLayout('admin-390');
 await captureVisual('admin-390');
 await page.setViewportSize({width:1280,height:900});
 // The username rule shows only as the error of a name that breaks it.
 assert.equal(await page.locator('#admin-create-username-error, #admin-create-username-hint').count(),0);
 await page.locator('#admin-create-username').fill('synthetic created');
 assert.equal(await page.locator('#admin-create-username-error').innerText(),'Use 1 to 64 ASCII letters, digits, “.”, “_” or “-”.');
 assert.equal(await page.locator('#admin-create-username').getAttribute('aria-describedby'),'admin-create-username-error');
 assert.ok(await button('Create user').isDisabled(),'a name the server would refuse is not sent');
 await page.locator('#admin-create-username').fill('synthetic-created');
 assert.equal(await page.locator('#admin-create-username-error').count(),0);
 const adminBefore=counts.get('/api/v1/admin/users')||0;
 await page.evaluate(()=>{window.originalRandom=Crypto.prototype.getRandomValues;window.entropyCalls=0;Crypto.prototype.getRandomValues=function(){window.entropyCalls++;throw new Error('synthetic entropy unavailable');};});
 await button('Create user').click();await idle();
 await page.getByText('Could not generate a secure password. Try again.',{exact:true}).waitFor();
 assert.equal(counts.get('/api/v1/admin/users')||0,adminBefore);
 assert.equal(await page.locator('#admin-generated-password').count(),0);
 await page.evaluate(()=>{Crypto.prototype.getRandomValues=function(array){window.entropyCalls++;return window.originalRandom.call(this,array);};});
 failCreate=true;await button('Create user').click();await idle();
 await page.getByText('Could not create user.',{exact:true}).waitFor();
 await page.waitForFunction(()=>document.activeElement?.id==='status-message',null,{timeout:3000});
 assert.equal(await page.locator('#admin-generated-password').count(),0);
 failCreate=false;await button('Create user').click();await idle();
 await page.locator('#admin-credential-result[open]').waitFor();
 assert.ok(await page.locator('#admin-generated-password').evaluate(e=>/^[A-Za-z0-9_-]{24}$/.test(e.textContent)),'generated result length/alphabet');
 assert.ok(await page.evaluate(()=>window.entropyCalls>=3),'WebCrypto used on create');
 await page.evaluate(()=>{window.originalClipboardWrite=Clipboard.prototype.writeText;Clipboard.prototype.writeText=()=>Promise.reject(new Error('synthetic denied'));});
 await button('Copy').click();await page.getByText('Could not copy. Try again.',{exact:true}).waitFor();
 assert.equal(await page.getByText('Copied',{exact:true}).count(),0);
 await page.evaluate(()=>{Clipboard.prototype.writeText=()=>new Promise(resolve=>{window.finishCopy=resolve;});});
 await button('Copy').click();await page.getByText('Copying…',{exact:true}).waitFor();
 assert.equal(await page.getByText('Copied',{exact:true}).count(),0,'success waits for clipboard promise');
 await page.evaluate(()=>window.finishCopy());await page.getByText('Copied',{exact:true}).waitFor();
 await page.evaluate(()=>{Clipboard.prototype.writeText=window.originalClipboardWrite;});
 await button('Close').click();assert.equal(await page.locator('#admin-generated-password').count(),0);
 const createdRow=page.getByRole('row').filter({has:page.getByRole('rowheader',{name:/^synthetic-created/})});
 await createdRow.getByRole('button',{name:'Reissue password',exact:true}).click();
 // Reissuing invalidates the user's credentials, so it asks first; cancelling sends nothing.
 const reissueDialog=page.locator('#admin-confirm-'+uid(12));
 await reissueDialog.waitFor();
 assert.ok((await reissueDialog.innerText()).includes('passkeys and sessions stop working'));
 await reissueDialog.getByRole('button',{name:'Cancel',exact:true}).click();await reissueDialog.waitFor({state:'detached'});
 assert.equal(counts.get('/api/v1/admin/users/'+uid(12)+'/temporary-password')||0,0);
 await createdRow.getByRole('button',{name:'Reissue password',exact:true}).click();
 await reissueDialog.getByRole('button',{name:'Reissue password',exact:true}).click();await idle();
 await page.locator('#admin-credential-result[open]').waitFor();
 assert.equal(counts.get('/api/v1/admin/users/'+uid(12)+'/temporary-password'),1);
 assert.equal(await page.getByText('Copied',{exact:true}).count(),0,'copy state cannot leak between generated results');
 assert.ok(await page.locator('#admin-generated-password').evaluate(e=>/^[A-Za-z0-9_-]{24}$/.test(e.textContent)));
 await page.keyboard.press('Escape');assert.equal(await page.locator('#admin-generated-password').count(),0);
 const otherRow=page.getByRole('row').filter({has:page.getByRole('rowheader',{name:other.username,exact:true})});
 // Busy-locked controls keep their look; only unavailable ones use the dashed outline.
 adminPatchHold=new Promise(resolve=>{releaseAdminPatch=resolve;});
 await otherRow.getByRole('button',{name:'Re-enable',exact:true}).click();
 const enableDialog=page.locator('#admin-confirm-'+other.id);
 assert.ok((await enableDialog.innerText()).includes('Automatic claiming turns OFF'));
 await enableDialog.getByRole('button',{name:'Re-enable',exact:true}).click();
 await page.locator('fieldset.app-shell[aria-busy=true]').waitFor();
 const lockedDelete=otherRow.getByRole('button',{name:'Delete user',exact:true});
 assert.ok(await lockedDelete.isDisabled(),'busy shell locks every action');
 assert.equal(await lockedDelete.getAttribute('disabled'),null,'busy lock comes from the fieldset, not the button');
 const busyLook=await look(lockedDelete);
 assert.equal(busyLook.border,'solid','busy-locked action is not styled as unavailable');
 assert.notEqual(busyLook.background,'rgba(0, 0, 0, 0)','busy-locked action keeps its fill');
 assert.equal(await lockedDelete.evaluate(e=>getComputedStyle(e).cursor),'progress');
 assert.equal((await look(ownRow.getByRole('button',{name:'Delete user',exact:true}))).border,'dashed','unavailable action stays dashed while busy');
 releaseAdminPatch();adminPatchHold=null;await idle();
 await page.getByText('User re-enabled. Old sessions stay signed out, and automatic claiming is off until the user turns it on again in Settings.',{exact:true}).waitFor();
 await otherRow.getByRole('button',{name:'Delete user',exact:true}).click();
 const deletion=page.locator('#admin-delete-'+other.id);
 await deletion.waitFor();await eyes(['admin-delete-password-'+other.id]);
 await deletion.getByLabel('Your current password',{exact:true}).fill('synthetic-password-123');
 await deletion.getByLabel('Exact target username',{exact:true}).fill(other.username+' ');
 assert.ok(await deletion.getByRole('button',{name:'Delete user',exact:true}).isDisabled());
 await deletion.getByLabel('Exact target username',{exact:true}).fill(other.username);
 await deletion.getByRole('button',{name:'Delete user',exact:true}).click();await idle();
 await page.getByText('User deletion accepted; completion is not confirmed.',{exact:true}).waitFor();
 assert.equal(adminDeletes,1);
 assert.ok(await otherRow.isVisible(),'202 is not proof the target is gone');
 stage='session lifecycle';
 // Existing failed logout/retry/reload and real WebAuthn assertion boundary.
 failLogout=true;await menu('Sign out');await button('Retry server logout').waitFor();
 await page.getByText(/server logout is unconfirmed/).waitFor();
 assert.equal(await page.locator('#game-panel-genshin').count(),0);
 assert.ok((await context.cookies()).some(c=>c.name==='attos_session'&&c.value==='synthetic-a'));
 await page.waitForURL(origin+'/login');
 await page.reload();await dashboard();
 await menu('Sign out');await button('Retry server logout').waitFor();failLogout=false;
 await button('Retry server logout').click();await button('Sign in').waitFor();
 assert.equal((await context.cookies()).filter(c=>c.name==='attos_session').length,0);
 await page.locator('#login-username').fill('');
 await page.locator('#login-passkey').click();await dashboard();
 assert.deepEqual(passkeyOptionsBody,{});
 assert.equal(counts.get('/api/v1/auth/passkey/options'),1);assert.equal(counts.get('/api/v1/auth/passkey/verify'),1);
 stage='app login';
 const challenge=appLoginChallenge;
 await page.goto(origin+'/app-login?challenge='+challenge);
 await page.getByRole('heading',{name:'Sign in to the app',exact:true}).waitFor();
 await page.getByText(`Sign in to the AHD app as ${user.username}.`,{exact:true}).waitFor();
 await button('Allow sign-in').click();await button('Return to the app').waitFor();
 assert.equal(counts.get('/api/v1/me/app-login'),1);
 await button('Cancel').click();await dashboard();
 // Reissued, verified/readable account goes straight from mandatory change to ready.
 await menu('Sign out');user.must_change_password=true;
 await signIn(user);await page.locator('#new-password').waitFor();await idle();
 assert.equal(await page.locator('#current-password').count(),0);
 const verifyBefore=counts.get('/api/v1/me/hoyolab/verify');
 await change();await dashboard();
 assert.equal(counts.get('/api/v1/me/hoyolab/verify'),verifyBefore,'verified linkage needs no fabricated reissue gate');
 await menu('Sign out');await button('Sign in').waitFor();await signIn(other);await dashboard();
 await genshin.locator('.resource strong').getByText('77',{exact:true}).waitFor();
 assert.ok((await context.cookies()).some(c=>c.name==='attos_session'&&c.value==='synthetic-b'));
 await openMenu();assert.equal(await drawer.getByRole('button',{name:'Administration',exact:true}).count(),0);await page.keyboard.press('Escape');
 await settings('security');expirePasswordSession=true;
 const passwordBefore=counts.get('/api/v1/me/password');await change('synthetic-password-123');
 await button('Sign in').waitFor();assert.equal(counts.get('/api/v1/me/password'),passwordBefore+1);
 await page.getByText('Please sign in again.',{exact:true}).waitFor();
 expirePasswordSession=false;await signIn(other);await dashboard();await menu('Sign out');await button('Sign in').waitFor();
 // Public mobile docs never probe authenticated resources.
 await page.setViewportSize({width:390,height:844});await context.clearCookies();
 const apiBefore=[...counts].filter(([p])=>p.startsWith('/api/v1/'));
 await page.goto(origin+'/docs');
 await page.getByRole('heading',{name:apiTitle,exact:true}).waitFor();
 assert.equal(await page.locator('#login-username').count(),0);assert.equal(counts.get('/openapi.json'),docsReads+1);
 assert.deepEqual([...counts].filter(([p])=>p.startsWith('/api/v1/')),apiBefore);
 stage='docs-i18n';
 await page.getByRole('columnheader',{name:'Path',exact:true}).waitFor();
 await page.evaluate(()=>localStorage.setItem('ahd-language','ja'));await page.reload();
 await page.getByText('APIドキュメント',{exact:true}).waitFor();
 await page.getByRole('columnheader',{name:'パス',exact:true}).waitFor();
 await page.getByRole('columnheader',{name:'メソッド',exact:true}).waitFor();
 assert.equal(await page.locator('html').getAttribute('lang'),'ja');
 await auditLayout('docs-390-ja');
 await captureVisual('docs-390-ja');
 assert.equal(counts.get('/openapi.json'),docsReads+2);
 assert.deepEqual([...counts].filter(([p])=>p.startsWith('/api/v1/')),apiBefore,'translated public docs still make no authenticated requests');
 // Besides language and theme only the open/closed state of folded sections persists.
 assert.deepEqual(await page.evaluate(()=>Object.keys(localStorage).filter(key=>!key.startsWith('ahd-section:')).sort()),['ahd-language','ahd-theme'],'only non-sensitive preferences persist');
 assert.ok(await page.evaluate(()=>Object.keys(localStorage).filter(key=>key.startsWith('ahd-section:')).every(key=>['open','closed'].includes(localStorage.getItem(key)))),'a folded section stores only its state');
 stage='locale-default';
 // Without a saved language the first Japanese or English entry of navigator.languages decides (else English), and it is not saved.
 for(const [languages,expected] of [[['de-DE'],'en'],[['fr-FR','ja-JP'],'ja'],[['en-US','ja-JP'],'en']]){
  const fresh=await browser.newContext({viewport:{width:390,height:844},locale:languages[0]});
  await fresh.addInitScript(list=>Object.defineProperty(Navigator.prototype,'languages',{get:()=>list}),languages);
  await fresh.route('**/*',route=>new URL(route.request().url()).origin===origin?route.continue():route.abort());
  const tab=await fresh.newPage();await tab.goto(origin+'/login');
  await tab.getByRole('button',{name:expected==='ja'?'ログイン':'Sign in',exact:true}).waitFor();
  assert.equal(await tab.locator('html').getAttribute('lang'),expected,languages.join());
  assert.equal(await tab.evaluate(()=>localStorage.getItem('ahd-language')),null,'an unchosen language is not saved');
  await fresh.close();
 }
 assert.deepEqual(errors,[],'release CSP/Wasm errors');assert.deepEqual(failures,[]);
 stage='layout-audit';
 const auditSummary=auditSession.writeReport();
 if(!auditSummary.ok){
  const brief=auditSummary.scenarios.filter(s=>!s.ok).map(s=>({scenario:s.scenario,viewport:s.viewport,untracked:s.untracked.map(v=>({rule:v.rule,selector:v.selector||v.first?.selector,message:v.message}))}));
  console.error('Layout audit untracked violations:',JSON.stringify(brief,null,2));
 }
 assert.equal(auditSummary.ok,true,'layout audit must have zero untracked violations');
 console.log(`Dioxus production browser regressions passed (${auditSummary.scenarioCount} layout-audit scenarios, ${auditSummary.allowlistedViolations} tracked allowlisted; synthetic implemented API fixtures).`);
}catch(error){
 auditSession.writeReport();
 // Report only source location/type, never assertion values or Playwright call logs.
 const location=error.stack?.match(/browser\.mjs:\d+:\d+/)?.[0];
 console.error('Browser check failed:',JSON.stringify({stage,type:error.name,location,errors,failures,requests:Object.fromEntries(counts)}));
 process.exitCode=1;
}finally{allowLogin();allowSettings();releasePasskeys();releaseAdminPatch();if(browser)await browser.close();await new Promise(resolve=>server.close(resolve));}

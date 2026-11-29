var PO={};
var $=function(s){var e=document.querySelector(s);if(e)return e;for(var k in PO){var w=PO[k].w;if(w&&!w.closed){e=w.document.querySelector(s);if(e)return e}}return null};
var QA=function(s){var a=[].slice.call(document.querySelectorAll(s));for(var k in PO){var w=PO[k].w;if(w&&!w.closed)a=a.concat([].slice.call(w.document.querySelectorAll(s)))}return a};
document.querySelectorAll('#nav a[data-p]').forEach(function(a){a.onclick=function(){
 document.querySelectorAll('#nav a,.page').forEach(function(e){e.classList.remove('on')});
 a.classList.add('on');$('#'+a.dataset.p).classList.add('on');if(a.dataset.p=='stream')renderScenes()}});
// Слои: x,y,w,h в процентах холста (кадр 1920×1080)
var CAT=[{n:'Плеер',d:'Обложка, название трека и кто заказал',x:2,y:78,w:32,h:18,t:'Midnight City',u:'Заказал: Tysune_42'},
{n:'Донаты',d:'Карточка нового доната',x:66,y:3,w:32,h:14,t:'Фоксяндрия Неозможная — 3 850 ₽',u:'Спасибо за стрим!'},
{n:'Тосты',d:'Всплывающие сообщения бота',x:68,y:78,w:30,h:18,t:'Привет, mint_fox!',u:'Сообщение бота'},
{n:'Чат',d:'Лента сообщений Twitch',x:2,y:5,w:24,h:50,t:'Чат Twitch',u:'Лента сообщений'},
{n:'Аукцион',d:'Лоты, ставки и таймер',x:38,y:5,w:26,h:30,t:'Аукцион',u:'Dark Souls III — 1 200'},
{n:'Колесо',d:'Колесо фортуны',x:36,y:40,w:28,h:36,t:'Колесо фортуны',u:'Появляется при запуске'},
{n:'Цель донатов',d:'Полоса сбора средств',w:30,h:10,t:'Цель: 31 000 / 200 000 ₽',u:'На новый микрофон'},
{n:'Последний донат',d:'Кто задонатил последним',w:24,h:9,t:'Последний донат',u:'Фоксяндрия Неозможная — 3 850 ₽'},
{n:'Алерты Twitch',d:'Фоллоу, подписки и рейды',w:28,h:14,t:'Новый фоллоу',u:'mint_fox'},
{n:'Медиа из сценариев',d:'Куда выводятся картинки и видео из «Баллов»',w:30,h:30,t:'Медиа',u:'Картинки, GIF и видео из сценариев'},
{n:'Часы',d:'Текущее время',w:12,h:8,t:'14:36',u:'Время'},
{n:'Счётчик зрителей',d:'Сколько людей смотрит',w:16,h:8,t:'128',u:'Зрителей сейчас'},
{n:'Свой текст',d:'Любая надпись на экране',w:24,h:8,t:'Ваш текст',u:'Задайте его в настройках'}];
// Виды, которых оверлей в OBS ещё не рисует (нет в KINDS у overlay.js): по умолчанию они выключены и не предлагаются в списке «Добавить виджет».
// Включаются в «Настройки» → «Режим разработчика». Слои этих видов, уже стоящие на сцене, не трогаем.
var EXP={'Донаты':1,'Тосты':1,'Последний донат':1};
// Вкладки меню, которые пока не готовы: скрыты, пока в режиме разработчика не включены (p — id страницы, g — id группы меню, если это группа)
var DEVTABS=[{k:'music',p:'music',n:'Музыка',d:'Очередь треков и плеер'},{k:'bot',p:'bot',n:'Бот',d:'Команды и сообщения бота'}];
function devLoad(){var d={on:false,w:{},t:{},nb:false};if(window.__SAFE_MODE)return d;try{var r=JSON.parse(localStorage.getItem('ffla-dev'));if(r&&typeof r=='object'){d.on=r.on===true;d.nb=r.nb===true;if(r.t&&typeof r.t=='object')DEVTABS.forEach(function(x){if(r.t[x.k]===true)d.t[x.k]=true});if(r.w&&typeof r.w=='object')Object.keys(EXP).forEach(function(k){if(r.w[k]===true)d.w[k]=true})}}catch(e){}return d}
var DV=devLoad();
function devSave(){try{localStorage.setItem('ffla-dev',JSON.stringify(DV))}catch(e){}}
function wipOff(){return DV.on&&DV.nb===true}
function tabOn(x){return DV.on&&DV.t[x.k]===true}
function devNav(){DEVTABS.forEach(function(x){var el=x.g?document.getElementById(x.g):document.querySelector('#nav a[data-p="'+x.p+'"]');if(!el)return;var off=!tabOn(x);el.hidden=off;
 if(off){var pg=document.getElementById(x.p);if(x.g)pg=null;var cur=document.querySelector('.page.on');var ids=x.g?[].map.call(el.querySelectorAll('a[data-p]'),function(a){return a.dataset.p}):[x.p];if(cur&&ids.indexOf(cur.id)>=0){var h=document.querySelector('#nav a[data-p="home"]');if(h)h.click()}}})}
function catOn(c){return !EXP[c.n]||(DV.on&&DV.w[c.n]===true)}
var DEF=CAT.filter(function(c){return !EXP[c.n]&&c.x!==undefined});   // стартовая сцена: только то, что есть в OBS (плеер и чат)
// Свои настройки каждого виджета: [ключ, название, тип(t/r/n/s), по умолчанию, мин/варианты, макс]
var ACS=['ac','Цвет акцента','c','#ff7a1a'],ANS=['an','Анимация появления','s','Плавно',['Плавно','Снизу','Слева','Без анимации']];
var WS={'Плеер':[['cover','Показывать обложку','t',1],['sz','Размер текста, %','r',100,70,150],['st','Стиль','s','Капсула',['Капсула','Плоский','Тёмный']],ACS],
'Донаты':[['dur','Время показа, сек','r',8,3,20],['snd','Звук','t',1],['min','Минимальная сумма, ₽','n',0],ANS,ACS],
'Тосты':[['max','Показывать сразу','r',4,1,8],['dur','Время показа, сек','r',6,2,15],ANS],
'Чат':[['sz','Размер текста, %','r',100,70,150],['bots','Скрывать сообщения ботов','t',1],ACS],
'Аукцион':[['tm','Показывать таймер','t',1],['top','Сколько лотов показывать','r',3,1,6],ACS],
'Колесо':[['snd','Звук вращения','t',1]],
'Последний донат':[['cnt','Сколько показывать','r',1,1,5]],
'Часы':[['sec','Показывать секунды','t',0],['h24','24-часовой формат','t',1]],
'Счётчик зрителей':[['ic','Показывать значок','t',1]],
'Свой текст':[['txt','Текст','x','Ваш текст']]};
function cl(o){return JSON.parse(JSON.stringify(o))}
function mk(){return DEF.map(function(b){var l=cl(b);l.k=b.n;l.bw=l.w;l.bh=l.h;l.s=100;l.o=100;l.x0=l.x;l.y0=l.y;l.c={};return l})}
function fix(a){a.forEach(function(l){if(!l.bw){var f=(l.s||100)/100;l.bw=l.w;l.bh=l.h;l.w*=f;l.h*=f}if(!l.k)l.k=l.n;if(!l.c)l.c={}});return a}
var BP=[{n:'Классика',b:1,layers:mk()},{n:'Только плеер и донаты',b:1,layers:mk().map(function(l,i){l.off=i>1;return l})}];
var S=null;try{S=JSON.parse(localStorage.getItem('ffla1'))}catch(e){}
if(!S||!S.ov||!S.ov.length)S={cur:0,ov:[{name:'Основной',layers:mk()}],pr:[]};
S.ov.forEach(function(o){fix(o.layers)});S.pal=S.pal||[];
// Общий стиль виджетов (wtheme.js): один набор оформления на все сцены; у виджета свои настройки главнее
S.theme=window.SAW&&SAW.theme?SAW.theme.clean(S.theme):{};
function persist(){try{localStorage.setItem('ffla1',JSON.stringify(S,function(k,v){return k=='bg'?undefined:v}))}catch(e){}}
var T='a b v g d e e zh z i y k l m n o p r s t u f h c ch sh sch _ y _ e yu ya'.split(' ');
function slug(n){var r='';n.toLowerCase().split('').forEach(function(c){var i='абвгдеёжзийклмнопрстуфхцчшщъыьэюя'.indexOf(c);r+=i>=0?T[i]:c});return r.replace(/[^a-z0-9]+/g,'-').replace(/^-|-$/g,'')||'scene'}
function slugFor(i){var b=slug(S.ov[i].name),k=0;for(var j=0;j<i;j++)if(slug(S.ov[j].name)==b)k++;return k?b+'-'+(k+1):b}
function esc(t){return String(t).replace(/[&<>]/g,function(c){return{'&':'&amp;','<':'&lt;','>':'&gt;'}[c]})}
function flash(m){var t=$('#toast');t.textContent=m;var shown=t.classList.contains('show');t.style.display='block';if(!shown){void t.offsetWidth;t.classList.add('show')}else if(t.animate)t.animate([{transform:'translateX(-50%) scale(1.05)'},{transform:'translateX(-50%) scale(1)'}],{duration:260,easing:'cubic-bezier(.34,1.56,.64,1)'});clearTimeout(flash.t);clearTimeout(flash.h);flash.t=setTimeout(function(){t.classList.remove('show');flash.h=setTimeout(function(){t.style.display='none'},300)},1800)}
// Выбор пользователя в полосе инструментов запоминается; по умолчанию всё выключено
function loadTP(){var d={pv:false,sn:false,gr:false,fq:true};try{var r=JSON.parse(localStorage.getItem('ffla-edtools'));if(r&&typeof r=='object'){d.pv=r.pv===true;d.sn=r.sn===true;d.gr=r.gr===true;d.fq=r.fq!==false}}catch(e){}return d}
function saveTP(){try{localStorage.setItem('ffla-edtools',JSON.stringify(TP))}catch(e){}}
var TP=loadTP(),L,sel=-1,pv=TP.pv,sn=TP.sn,clip=null,cv=$('#cv'),FQ={x:null,y:null},HU=[],HR=[],hl=0,hk='';
function hist(k){var t=Date.now();if(k&&k==hk&&t-hl<800){hl=t;return}hk=k||'';hl=t;HU.push(JSON.stringify(L));if(HU.length>60)HU.shift();HR=[]}
function undo(){if(!HU.length){flash('Нечего отменять');return}HR.push(JSON.stringify(L));L=S.ov[S.cur].layers=JSON.parse(HU.pop());sel=-1;hk='';dirty(1);draw();flash('Действие отменено')}
function redo(){if(!HR.length){flash('Нечего возвращать');return}HU.push(JSON.stringify(L));L=S.ov[S.cur].layers=JSON.parse(HR.pop());sel=-1;hk='';dirty(1);draw();flash('Действие возвращено')}
function dirty(d){$('#sb').hidden=!d;$('#sb2').hidden=!d;if(d&&!$('#wsv').hidden&&(TM||L&&L[sel]))rPV(false);$('#dt').className='dirty'+(d?' d':'');$('#dt em').textContent=d?'Есть несохранённые изменения':'Всё сохранено'}
function clamp(l){l.w=Math.min(l.w,100);l.h=Math.min(l.h,100);l.x=Math.max(0,Math.min(100-l.w,l.x));l.y=Math.max(0,Math.min(100-l.h,l.y))}
function place(e,l){e.style.cssText='left:'+l.x+'%;top:'+l.y+'%;width:'+l.w+'%;height:'+l.h+'%;opacity:'+l.o/100}
function draw(){
 pvClear();$('#layers').innerHTML='';cv.querySelectorAll('.lyr').forEach(function(e){e.remove()});
 L.forEach(function(l,i){
  var d=document.createElement('div');d.className='ch'+(i==sel?' on':'');d.dataset.i=i;
  d.innerHTML='<i class="grip">⠿</i><input type="checkbox" class="sw"'+(l.off?'':' checked')+' aria-label="Показывать"><span>'+esc(l.n)+'</span><button class="x" aria-label="Удалить виджет">×</button>';
  d.onclick=function(){if(performance.now()-dgT<300)return;selectFast(i)};d.title='Перетащите, чтобы поменять порядок. Двойной клик — переименовать';d.ondblclick=function(){inlineEdit(d.querySelector('span'),l.n,function(v){renameL(l,v);draw()})};
  d.querySelector('input').onclick=function(e){e.stopPropagation();hist();l.off=!this.checked;dirty(1);draw()};
  d.querySelector('.x').onclick=function(e){e.stopPropagation();sel=i;delSel()};
  d.onpointerdown=function(ev){layerDrag(d,i,ev)};
  $('#layers').insertBefore(d,$('#layers').firstChild);
  var e=document.createElement('div');e.className='lyr'+(i==sel?' on':'')+(l.off?' off':'')+(pv?' pv':'');e.dataset.i=i;place(e,l);
  if(pv){e.title=l.n;fillPv(e,l,i)}else e.innerHTML='<span>'+esc(l.n)+'</span>';
  ['nw','ne','sw','se'].forEach(function(c){var h=document.createElement('div');h.className='hd hd-'+c;
   h.onpointerdown=function(ev){ev.stopPropagation();if(ev.button)return;ev.preventDefault();h.setPointerCapture(ev.pointerId);
    var r=cv.getBoundingClientRect(),sx=ev.clientX,sy=ev.clientY,o={x:l.x,y:l.y,w:l.w,h:l.h};
    var mv=0;h.onpointermove=function(m){if(!mv){mv=1;hist();fqMv(1)}var dx=(m.clientX-sx)/r.width*100,dy=(m.clientY-sy)/r.height*100,MIN=5,G=function(v){return sn?Math.round(v/2.5)*2.5:v},L=o.x,R=o.x+o.w,T=o.y,B=o.y+o.h;
     // Двигаются только тянутые края; противоположные стоят на месте (иначе сетка и ограничение минимума сдвигали блок на пару пикселей).
     if(c.indexOf('w')>=0)L=Math.min(Math.max(G(o.x+dx),0),R-MIN);
     if(c.indexOf('e')>=0)R=Math.max(Math.min(G(o.x+o.w+dx),100),L+MIN);
     if(c.indexOf('n')>=0)T=Math.min(Math.max(G(o.y+dy),0),B-MIN);
     if(c.indexOf('s')>=0)B=Math.max(Math.min(G(o.y+o.h+dy),100),T+MIN);
     var x=L,y=T,w=R-L,hh=B-T;
     l.x=x;l.y=y;l.w=w;l.h=hh;l.s=Math.round(w/l.bw*100);place(e,l);pvFit(i);dirty(1);sync()};
    h.onpointerup=function(){h.onpointermove=null;fqMv(0);draw()}};
   e.appendChild(h)});
  var gr=document.createElement('button');gr.className='gr';gr.setAttribute('aria-label','Настройки виджета');gr.innerHTML=GEAR;
  gr.onpointerdown=function(ev){ev.stopPropagation()};gr.onclick=function(ev){ev.stopPropagation();openWS(i)};e.appendChild(gr);
  e.onpointerdown=function(ev){if(ev.button)return;selectFast(i);var r=cv.getBoundingClientRect(),sx=ev.clientX,sy=ev.clientY,ox=l.x,oy=l.y;e.setPointerCapture(ev.pointerId);
   var mv=0;e.onpointermove=function(m){if(!mv){mv=1;hist();fqMv(1)}l.x=ox+(m.clientX-sx)/r.width*100;l.y=oy+(m.clientY-sy)/r.height*100;
    if(sn){l.x=Math.round(l.x/2.5)*2.5;l.y=Math.round(l.y/2.5)*2.5}
    clamp(l);e.style.left=l.x+'%';e.style.top=l.y+'%';dirty(1);sync()};
   e.onpointerup=function(){e.onpointermove=null;fqMv(0);draw()}};
  cv.appendChild(e)});
 PVC.chats.forEach(function(x){x.api.fit()});pvLive();showInsp();if(!$('#wsv').hidden)renderWV()}
// Превью слоёв: на холсте рисуется настоящий вид виджета (как в OBS), а не название.
// «Чат» — тем же кодом, что оверлей (SAW.chat), в натуральный размер сцены и уменьшенный масштабом холста,
// поэтому «16 px» в настройках = 16 px в OBS. Остальные виджеты — теми же шаблонами, что и во вкладке «Настройки виджетов».
var PVC={chats:[],off:null,raf:0};
function pvClear(){PVC.chats.forEach(function(x){x.api.destroy()});PVC.chats=[];if(PVC.off){PVC.off();PVC.off=null}}
function pvK(){var k=cv.clientWidth/RS().w;return k>0?k:1}
// в редакторе сообщения не исчезают по таймеру: иначе чат «опустеет» и не будет видно, как он выглядит
function RV(l,wd){return SAW.theme.resolve(wd,S.theme,wd.migrate?wd.migrate(l.c):l.c,l.th)}
function pvVals(l,wd){var v=RV(l,wd);v.life=0;return wd.previewValues?wd.previewValues(v):v}
function pvOpts(l){return{mode:'obs',preview:true,w:l.w*RX(),h:l.h*RY(),k:pvK()}}
function fillPv(e,l,i){
 var h=document.createElement('div');h.className='pvc pvin';e.insertBefore(h,e.firstChild);
 var wd=window.SAW&&SAW.forKind(l.k),W=wd&&SAW[wd.id];
 if(W&&W.create){var api=W.create(h,pvVals(l,wd),pvOpts(l));PVC.chats.push({i:i,l:l,wd:wd,api:api});
  if(api.setMessages){var real=window.SA&&SA.chatMessages?SA.chatMessages().slice(-40):[];api.setMessages(real.length?real:W.demo())}
  else if(api.setState){api.setState((window.SA&&SA.musicLive&&SA.musicLive())||W.demo())}
   else if(api.setGoal){api.setGoal(W.demo())}else if(api.setViewers){api.setViewers(W.demo())}else if(api.showSample){api.showSample(false)}return}
 h.style.setProperty('--pa',colorOf(gv(l,'ac')));h.style.fontSize='calc('+(FS[l.k]||'min(3.4cqw,7cqh)')+'*'+(gv(l,'sz')||100)/100+')';
 h.innerHTML=pvHTML(l,false);
 var c=h.querySelector('#pvclk');if(c){c.removeAttribute('id');c.classList.add('clk')}}
// подгонка чата под новый размер слоя или масштаб холста (не чаще одного раза за кадр)
function pvFit(i){if(PVC.raf)return;PVC.raf=requestAnimationFrame(function(){PVC.raf=0;PVC.chats.forEach(function(x){if(L[x.i]===x.l)x.api.update(pvVals(x.l,x.wd),pvOpts(x.l))})})}
function pvLive(){if(!PVC.chats.length||!window.SA)return;var offs=[];
 if(SA.onChatLive&&SA.chatMessages&&SA.chatMessages().length)offs.push(SA.onChatLive(function(m){PVC.chats.forEach(function(x){if(x.api.push)x.api.push(m)})}));
 if(SA.bindPlayer)PVC.chats.forEach(function(x){if(x.api.setState)offs.push(SA.bindPlayer(x.api))});else if(SA.onMusicLive)offs.push(SA.onMusicLive(function(st){PVC.chats.forEach(function(x){if(x.api.setState)x.api.setState(st)})}));
 PVC.off=offs.length?function(){offs.forEach(function(f){if(f)f()})}:null}
if(window.ResizeObserver)new ResizeObserver(function(){if(pv&&PVC.chats.length)pvFit()}).observe(cv);
function draw2(){cv.querySelectorAll('.lyr').forEach(function(e){var l=L[+e.dataset.i];if(pv&&l){var o=e.querySelector('.pvc');if(o)o.remove();fillPv(e,l,+e.dataset.i)}});PVC.chats.forEach(function(x){x.api.fit()})}
cv.onpointerdown=function(e){if(!e.button&&e.target===cv)selectFast(-1)};
function selectFast(i){sel=i;document.querySelectorAll('.lyr,.ch').forEach(function(e){e.classList.toggle('on',+e.dataset.i==i)});showInsp()}
function showInsp(){var l=L[sel];if(!l)sel=-1;zbUpd();$('#isc').hidden=!!l;$('#iw').hidden=!l;$('#cnt').textContent=L.length;$('#tl').textContent=l?l.n:'Свойства';$('#it').classList.toggle('has',!!l);if(l){$('#nm').textContent=l.n;sync();fqSync()}else fqPos()}
function sync(){var l=L[sel];if(!l)return;$('#px').value=Math.round(l.x*RX());$('#py').value=Math.round(l.y*RY());
 $('#sz').textContent='Размер '+Math.round(l.w*RX())+' × '+Math.round(l.h*RY())+' px';
 $('#sc').value=l.s;$('#op').value=l.o;$('#vs').textContent=l.s+'%';$('#vo').textContent=l.o+'%';
 $('#fqo').value=l.o;$('#fqov').textContent=l.o+'%';fqPos()}
// «Масштаб» быстрой панели — масштаб СОДЕРЖИМОГО виджета (параметр «Масштаб всего виджета» из его настроек; у старых виджетов — «Размер текста»),
// а не размер рамки (рамку по-прежнему тянут за угол, а её масштаб — в «Свойствах» справа).
function fqKey(l){var wd=window.SAW&&SAW.forKind(l.k);
 if(wd){var f=SAW.allFields(wd.schema).filter(function(x){return x.key=='scale'})[0];return f?{wd:wd,key:'scale',min:f.min,max:f.max,def:f.def}:null}
 var d=(WS[l.k]||[]).filter(function(f){return f[0]=='sz'})[0];return d?{key:'sz',min:d[4],max:d[5],def:d[3]}:null}
function fqSync(){var l=L[sel],k=l&&fqKey(l),s=$('#fqs'),v;s.disabled=!k;
 if(!k){$('#fqsv').textContent='—';return}
 v=k.wd?RV(l,k.wd)[k.key]:gv(l,k.key);if(typeof v!='number')v=k.def;
 s.min=k.min;s.max=k.max;s.value=v;$('#fqsv').textContent=Math.round(v)+'%'}
// Быстрая панель (как в Фотошопе): висит над выбранным виджетом, пока он выбран. Те же поля и та же отмена, что в «Свойствах»:
// ползунки просто вызывают обработчики #sc и #op. Ручное положение (FQ) — потянуть за ⠿, двойной клик возвращает к виджету.
// пока виджет двигают или тянут за угол, панель мягко гаснет (плавность — transition в CSS; при выключенных «Анимациях» гаснет сразу), потом появляется на новом месте
var FQM=false;function fqMv(on){FQM=!!on;var b=$('#fq');if(b)b.classList.toggle('mv',FQM)}
function fqPos(){var b=$('#fq'),l=L&&L[sel],e=l&&!l.off&&cv.querySelector('.lyr.on');
 if(!TP.fq||!e||!$('#wsv').hidden){b.hidden=true;return}
 b.hidden=false;var st=b.parentNode,sr=st.getBoundingClientRect(),r=e.getBoundingClientRect(),bw=b.offsetWidth,bh=b.offsetHeight,x,y;
 if(!sr.width||!bw){return}
 var cr=cv.getBoundingClientRect(),lo=cr.left-sr.left,hi=cr.right-sr.left-bw;
 if(FQ.x!=null){x=FQ.x;y=FQ.y;x=Math.max(4,Math.min(st.clientWidth-bw-4,x))}
 else{x=r.left-sr.left+(r.width-bw)/2;y=r.top-sr.top-bh-8;if(y<4)y=r.bottom-sr.top+8;   // по центру виджета; у края кадра упирается в край холста
  x=hi<lo?lo:Math.max(lo,Math.min(hi,x))}
 y=Math.max(4,Math.min(st.clientHeight-bh-4,y));
 b.style.left=x+'px';b.style.top=y+'px'}
function renderWSX(l,b,wd){var ix=sel;function ly(){return L[ix]||l}ly().c=wd.migrate?wd.migrate(ly().c):ly().c;
 b.textContent='';var bar=document.createElement('div'),host=document.createElement('div');b.appendChild(bar);b.appendChild(host);
 // Свои настройки ОФОРМЛЕНИЯ виджета: всё, что задано в самом виджете, кроме поведения (wd.keep: фильтры, скорость, реакции…).
 // Считаем и то, что общий стиль не задаёт (готовый стиль пишет много своих ключей), иначе после «Вернуть» часть оформления оставалась.
 function ownLook(){var c=ly().c||{},keep=wd.keep||[],set={};SAW.allFields(wd.schema).forEach(function(f){set[f.key]=1});
  return Object.keys(c).filter(function(k){return c[k]!==undefined&&set[k]&&keep.indexOf(k)<0})}
 function bar_(){bar.textContent='';bar.className='wth-bar';
  var t=document.createElement('label');t.className='trow';t.innerHTML='<span>Следовать общему стилю</span>';
  var cb=document.createElement('input');cb.type='checkbox';cb.className='sw';cb.checked=ly().th!==false;
  cb.onchange=function(){hist();if(cb.checked)delete ly().th;else ly().th=false;dirty(1);mount_()};t.appendChild(cb);bar.appendChild(t);
  var n=ownLook().length,hasT=Object.keys(SAW.theme.base(wd,S.theme,true)).length>0;
  var p=document.createElement('p');p.className='mu wth-note';
  p.textContent=ly().th===false?'Виджет отвязан: общий стиль на него не действует.':!hasT?'Общий стиль пока пустой — виджет выглядит так, как настроен здесь.':n?'Свои настройки оформления у виджета (готовый стиль или правки): '+n+'.':'Все настройки внешнего вида берутся из общего стиля.';
  bar.appendChild(p);var r=document.createElement('div');r.className='wp-btns';
  if(n){var b1=document.createElement('button');b1.type='button';b1.textContent='Вернуть к общему стилю';b1.onclick=function(){hist();ownLook().forEach(function(k){delete ly().c[k]});dirty(1);mount_();flash('Виджет снова выглядит как общий стиль')};r.appendChild(b1)}
  var b2=document.createElement('button');b2.type='button';b2.textContent='Открыть общий стиль';b2.onclick=function(){openTheme()};r.appendChild(b2);bar.appendChild(r)}
 var pn=null;
 function mount_(){bar_();pn=SAW.panel.mount(host,wd,{get:function(){return ly().c},base:function(){return SAW.theme.base(wd,S.theme,ly().th)},
  set:function(p,t){hist('w'+t);Object.assign(ly().c,p);dirty(1);if(!bar.querySelector('.wp-btns button:not(:last-child)'))bar_()},
  del:function(k,t){hist('w'+t);k.forEach(function(x){delete ly().c[x]});dirty(1);bar_()},
  preset:function(p){hist();ly().c=SAW.applyPreset(wd,ly().c,p);dirty(1);bar_()},
  replace:function(c){hist();ly().c=c;dirty(1);bar_()}})}
 mount_()}
function renderWS(l,b){var wd=window.SAW&&SAW.forKind(l.k);if(wd){renderWSX(l,b,wd);return}b.innerHTML='';var d=WS[l.k]||[];if(!d.length)b.innerHTML='<p class="mu">У этого виджета пока нет своих настроек</p>';
 d.forEach(function(f){var v=l.c[f[0]];if(v===undefined)v=f[3];var w=document.createElement('div');
  if(f[2]=='t'){w.className='trow';w.innerHTML='<span>'+f[1]+'</span><input type="checkbox" class="sw"'+(v?' checked':'')+'>';w.querySelector('input').onchange=function(){hist('w'+f[0]);l.c[f[0]]=this.checked?1:0;dirty(1)}}
  else if(f[2]=='r'){w.className='rg';w.innerHTML='<label>'+f[1]+' <b>'+v+'</b></label><input type="range" min="'+f[4]+'" max="'+f[5]+'" value="'+v+'">';var bb=w.querySelector('b');w.querySelector('input').oninput=function(){hist('w'+f[0]);l.c[f[0]]=+this.value;bb.textContent=this.value;dirty(1)}}
  else if(f[2]=='n'){w.innerHTML='<label class="fl">'+f[1]+'<input type="number" min="0" value="'+v+'"></label>';w.querySelector('input').oninput=function(){hist('w'+f[0]);l.c[f[0]]=+this.value;dirty(1)}}
  else if(f[2]=='c'){colorCtl(l,f[0],w)}
  else if(f[2]=='x'){w.innerHTML='<label class="fl">'+f[1]+'<input type="text"></label>';var ti=w.querySelector('input');ti.value=v;ti.oninput=function(){hist('w'+f[0]);l.c[f[0]]=this.value;dirty(1);draw2()}}
  else{w.innerHTML='<label class="fl">'+f[1]+'<select>'+f[4].map(function(o){return'<option'+(o==v?' selected':'')+'>'+o+'</option>'}).join('')+'</select></label>';w.querySelector('select').onchange=function(){hist('w'+f[0]);l.c[f[0]]=this.value;dirty(1)}}
  b.appendChild(w)})}
function delSel(){var l=L[sel];if(!l)return;hist();clip=cl(l);L.splice(sel,1);sel=-1;dirty(1);draw();flash('Удалён: '+l.n+'. Вернуть можно через Ctrl + V')}
function paste(at){if(!clip)return;hist();var c=cl(clip);if(c.n.indexOf('(копия)')<0)c.n+=' (копия)';c.x=at?at.x:Math.min(c.x+3,100-c.w);c.y=at?at.y:Math.min(c.y+4,100-c.h);clamp(c);c.off=false;L.push(c);clip=cl(c);sel=L.length-1;dirty(1);draw();flash('Вставлено: '+c.n)}
document.addEventListener('keydown',function(e){if(!$('#overlay').classList.contains('on'))return;var wv=!$('#wsv').hidden,t=e.target,ed=(t.tagName=='INPUT'&&['text','number'].indexOf(t.type)>=0)||t.tagName=='TEXTAREA'||t.tagName=='SELECT';if(ed)return;
 var m=e.ctrlKey||e.metaKey;
 if(wv&&!(m&&(e.code=='KeyZ'||e.code=='KeyY')))return;
 if(e.code=='Delete'&&sel>=0){e.preventDefault();delSel()}
 else if(e.code=='F2'&&sel>=0){e.preventDefault();renameSel()}
 else if(m&&e.code=='ArrowUp'&&sel>=0){e.preventDefault();zmove(e.shiftKey?'front':'up')}
 else if(m&&e.code=='ArrowDown'&&sel>=0){e.preventDefault();zmove(e.shiftKey?'back':'down')}
 else if(m&&e.code=='KeyC'&&sel>=0){clip=cl(L[sel]);flash('Виджет скопирован')}
 else if(m&&e.code=='KeyV'&&clip){e.preventDefault();paste()}
 else if(m&&e.code=='KeyZ'){e.preventDefault();e.shiftKey?redo():undo()}
 else if(m&&e.code=='KeyY'){e.preventDefault();redo()}});
$('#tu').onclick=undo;
var GEAR='<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 00.3 1.8l.1.1a2 2 0 11-2.8 2.8l-.1-.1a1.7 1.7 0 00-1.8-.3 1.7 1.7 0 00-1 1.5V21a2 2 0 11-4 0v-.1a1.7 1.7 0 00-1.1-1.5 1.7 1.7 0 00-1.8.3l-.1.1a2 2 0 11-2.8-2.8l.1-.1a1.7 1.7 0 00.3-1.8 1.7 1.7 0 00-1.5-1H3a2 2 0 110-4h.1a1.7 1.7 0 001.5-1.1 1.7 1.7 0 00-.3-1.8l-.1-.1a2 2 0 112.8-2.8l.1.1a1.7 1.7 0 001.8.3H9a1.7 1.7 0 001-1.5V3a2 2 0 114 0v.1a1.7 1.7 0 001 1.5 1.7 1.7 0 001.8-.3l.1-.1a2 2 0 112.8 2.8l-.1.1a1.7 1.7 0 00-.3 1.8V9a1.7 1.7 0 001.5 1H21a2 2 0 110 4h-.1a1.7 1.7 0 00-1.5 1z"/></svg>';
var dgI=-1,dgT=0;
// Порядок слоёв: тянем строку мышью (pointer-события, а не HTML5 drag-and-drop: в окне Tauri на Windows он не срабатывает).
// Нажатая строка «вдавливается» (.press), потом едет за курсором (.drag); соседние строки раздвигаются, показывая, куда встанет слой
// (сдвиг transform, плавность — transition в CSS), на новом месте строка мягко встаёт (.settle). При выключенных «Анимациях» всё мгновенно.
function layerDrag(d,i,ev){
 if(ev.button||ev.target.closest('input,button'))return;
 var list=$('#layers'),sy=ev.clientY,top0=d.getBoundingClientRect().top,on=0,tgt=-1,above=false,rows,di,H=0;
 d.classList.add('press');
 function mv(m){
  if(!on){if(Math.abs(m.clientY-sy)<4)return;on=1;dgI=i;d.classList.remove('press');d.classList.add('drag');list.classList.add('dragging');try{d.setPointerCapture(m.pointerId)}catch(x){}
   rows=[].slice.call(list.querySelectorAll('.ch'));di=rows.indexOf(d);H=d.offsetHeight+(parseFloat(getComputedStyle(d).marginBottom)||0)}
  d.style.transform='translateY('+(m.clientY-sy)+'px)';
  // куда встанет строка: считаем по положению без сдвигов (offsetTop не зависит от transform), поэтому ничего не дрожит
  var y=m.clientY-top0+d.offsetTop,others=rows.filter(function(r){return r!==d}),pos=0;
  others.forEach(function(r){if(r.offsetTop+r.offsetHeight/2<y)pos++});
  if(!others.length||pos==di){tgt=-1;rows.forEach(function(r){if(r!==d)r.style.transform=''});return}   // слой остался на своём месте
  if(pos<others.length){tgt=+others[pos].dataset.i;above=true}else{tgt=+others[others.length-1].dataset.i;above=false}
  // строки между старым и новым местом сдвигаются на высоту строки: вниз, если слой поднимают, вверх, если опускают
  rows.forEach(function(r,j){if(r===d)return;r.style.transform=pos>di&&j>di&&j<=pos?'translateY('+(-H)+'px)':pos<di&&j>=pos&&j<di?'translateY('+H+'px)':''})}
 function end(m,ok){
  d.removeEventListener('pointermove',mv);d.removeEventListener('pointerup',up);d.removeEventListener('pointercancel',cancel);
  d.classList.remove('press','drag');d.style.transform='';
  if(!on)return;dgT=performance.now();dgI=-1;
  // сначала убираем сдвиги без плавности: после перестановки список всё равно строится заново
  rows.forEach(function(r){r.style.transform=''});list.classList.remove('dragging');
  if(ok&&tgt>=0){moveTo(i,tgt,above);var r=list.querySelector('.ch[data-i="'+sel+'"]');
   if(r){r.classList.add('settle');r.addEventListener('animationend',function(){r.classList.remove('settle')},{once:true})}}}
 function up(m){end(m,true)}function cancel(m){end(m,false)}
 d.addEventListener('pointermove',mv);d.addEventListener('pointerup',up);d.addEventListener('pointercancel',cancel);
 selectFast(i)}
function moveTo(from,to,above){if(from<0||from==to)return;hist();var l=L.splice(from,1)[0],t=to>from?to-1:to;L.splice(above?t+1:t,0,l);sel=L.indexOf(l);dirty(1);draw()}
// Анимация перестановки слоёв (FLIP): запоминаем, где строки стояли, после перестройки списка плавно «доезжаем» со старого места.
// При выключенных «Анимациях» (и «уменьшить анимацию» в системе) ничего не делаем — строки просто встают на место.
// Панель «Режим разработчика» на странице «Настройки»: главный выключатель и список виджетов в разработке.
function devPaint(){var tg=$('#devTg');if(!tg)return;tg.checked=DV.on;$('#devPanel').hidden=!DV.on;devNav();wipApply();var tb=$('#devTabs');if(tb){tb.textContent='';DEVTABS.forEach(function(x){var lb=document.createElement('label'),t=document.createElement('span'),b=document.createElement('b'),m=document.createElement('span'),cb=document.createElement('input');lb.className='set-row';t.className='set-t';m.className='mu';b.textContent='Вкладка «'+x.n+'»';m.textContent=x.d+'. Пока не разработана';t.appendChild(b);t.appendChild(m);cb.type='checkbox';cb.className='sw';cb.checked=DV.t[x.k]===true;cb.setAttribute('aria-label','Показывать вкладку «'+x.n+'» в меню');cb.onchange=function(){if(cb.checked)DV.t[x.k]=true;else delete DV.t[x.k];devSave();devNav()};lb.appendChild(t);lb.appendChild(cb);tb.appendChild(lb)});(function(){var lb=document.createElement('label'),t=document.createElement('span'),b=document.createElement('b'),m=document.createElement('span'),cb=document.createElement('input');lb.className='set-row';t.className='set-t';m.className='mu';b.textContent='Не размывать блоки «В разработке»';m.textContent='Неготовые блоки в «Обзоре» и «Окне стримера» снова станут чёткими и кликабельными. Они могут работать неправильно';t.appendChild(b);t.appendChild(m);cb.type='checkbox';cb.className='sw';cb.checked=DV.nb===true;cb.setAttribute('aria-label','Не размывать блоки в разработке');cb.onchange=function(){DV.nb=cb.checked;devSave();wipApply()};lb.appendChild(t);lb.appendChild(cb);tb.appendChild(lb)})()}var box=$('#devList');box.textContent='';
 CAT.filter(function(c){return EXP[c.n]}).forEach(function(c){
  var lb=document.createElement('label'),t=document.createElement('span'),b=document.createElement('b'),m=document.createElement('span'),cb=document.createElement('input');
  lb.className='set-row';t.className='set-t';m.className='mu';b.textContent=c.n;m.textContent=c.d+'. В OBS пока не отображается';t.appendChild(b);t.appendChild(m);
  cb.type='checkbox';cb.className='sw';cb.checked=DV.w[c.n]===true;cb.setAttribute('aria-label','Показывать «'+c.n+'» в списке виджетов');
  cb.onchange=function(){if(cb.checked)DV.w[c.n]=true;else delete DV.w[c.n];devSave()};
  lb.appendChild(t);lb.appendChild(cb);box.appendChild(lb)})}
if($('#devTg')){$('#devTg').onchange=function(){DV.on=this.checked;devSave();devPaint()};devPaint()}else devNav();
function layerSnap(){var m=new Map();[].forEach.call($('#layers').querySelectorAll('.ch'),function(r){var l=L[+r.dataset.i];if(l)m.set(l,r.getBoundingClientRect().top)});return m}
function layerFlip(snap){
 if(document.documentElement.getAttribute('data-motion')==='off'||(window.matchMedia&&matchMedia('(prefers-reduced-motion: reduce)').matches))return;
 var rows=[].slice.call($('#layers').querySelectorAll('.ch')),mv=[];
 rows.forEach(function(r){var l=L[+r.dataset.i],o=l&&snap.get(l);if(o==null)return;var dy=o-r.getBoundingClientRect().top;if(Math.abs(dy)<1)return;
  r.style.transition='none';r.style.transform='translateY('+dy+'px)';mv.push(r)});
 if(!mv.length)return;void $('#layers').offsetHeight;
 mv.forEach(function(r){r.style.transition='transform var(--m-med) var(--m-ease)';r.style.transform='';
  r.addEventListener('transitionend',function(){r.style.transition=''},{once:true})})}
function zmove(k){var l=L[sel];if(!l)return;var i=sel,j=k=='front'?L.length-1:k=='back'?0:k=='up'?i+1:i-1;
 if(j<0||j>=L.length||j==i){flash(k=='up'||k=='front'?'Виджет уже выше всех':'Виджет уже ниже всех');return}
 hist();var snap=layerSnap();L.splice(i,1);L.splice(j,0,l);sel=j;dirty(1);draw();layerFlip(snap);flash(k=='front'?'На переднем плане':k=='back'?'На заднем плане':k=='up'?'Поднят выше':'Опущен ниже')}
function zbUpd(){document.querySelectorAll('.zb button').forEach(function(x){var z=x.dataset.z,top=sel==L.length-1,bot=sel==0;x.disabled=sel<0||((z=='front'||z=='up')&&top)||((z=='down'||z=='back')&&bot)})}
document.querySelector('.zb').onclick=function(e){var b=e.target.closest('button[data-z]'),z=b&&!b.disabled&&b.dataset.z;if(z)zmove(z)};
$('#addw').onclick=function(){rCat();openM('cat')};
function copyW(){if(sel>=0){clip=cl(L[sel]);flash('Виджет скопирован')}}
function cnt(k){return L.filter(function(l){return l.k==k}).length}
function addW(c,at){hist();var n=cnt(c.n),l={n:c.n+(n?' '+(n+1):''),k:c.n,x:at?at.x:(100-c.w)/2,y:at?at.y:(100-c.h)/2,w:c.w,h:c.h,t:c.t,u:c.u,bw:c.w,bh:c.h,s:100,o:100,c:{}};clamp(l);l.x0=l.x;l.y0=l.y;L.push(l);sel=L.length-1;dirty(1);draw();flash('Добавлен: '+l.n)}
function rCat(){$('#catl').innerHTML=CAT.map(function(c,i){if(!catOn(c))return'';var n=cnt(c.n);return'<div class="row"><span><b>'+esc(c.n)+'</b> '+(n?'<span class="tag">на сцене: '+n+'</span>':'')+'<br><span class="mu">'+esc(c.d)+'</span></span><button class="pri" data-c="'+i+'">Добавить</button></div>'}).join('')}
function openM(id){var m=$('#'+id);m.classList.remove('out');m.classList.add('on')}function closeM(){document.querySelectorAll('.modal.on').forEach(function(m){m.classList.add('out');setTimeout(function(){if(m.classList.contains('out'))m.classList.remove('on','out')},170)})}
document.querySelectorAll('.modal').forEach(function(m){m.onclick=function(e){if(e.target===m||e.target.hasAttribute('data-close'))closeM()}});
$('#catl').onclick=function(e){var i=e.target.dataset.c;if(i!==undefined){addW(CAT[+i]);closeM()}};
$('#ad').onclick=function(){rCat();openM('cat')};
function hideMenu(){$('#cm').style.display='none'}
function menu(x,y,items){var m=$('#cm');m.innerHTML='';items.forEach(function(it){if(it==='-'){m.appendChild(document.createElement('hr'));return}
 var b=document.createElement('button');b.innerHTML='<span>'+it.t+'</span>'+(it.k?'<em>'+it.k+'</em>':'');b.disabled=!!it.dis;b.onclick=function(){if(!it.keep)hideMenu();it.f()};m.appendChild(b)});
 m.style.display='block';m.style.left=Math.max(4,Math.min(x,innerWidth-m.offsetWidth-8))+'px';m.style.top=Math.max(4,Math.min(y,innerHeight-m.offsetHeight-8))+'px'}
cv.oncontextmenu=function(e){e.preventDefault();var r=cv.getBoundingClientRect(),at={x:(e.clientX-r.left)/r.width*100,y:(e.clientY-r.top)/r.height*100},t=e.target.closest('.lyr'),X=e.clientX,Y=e.clientY;
 function addMenu(){menu(X,Y,[{t:'← Назад',keep:1,f:root},'-'].concat(CAT.filter(catOn).map(function(c){return{t:c.n,f:function(){addW(c,at)}}})))}
 function root(){menu(X,Y,[{t:'Копировать',k:'Ctrl+C',dis:sel<0,f:copyW},{t:'Вставить здесь',k:'Ctrl+V',dis:!clip,f:function(){paste(at)}},{t:'Добавить виджет ▸',keep:1,f:addMenu},'-',{t:'Отменить',k:'Ctrl+Z',dis:!HU.length,f:undo}])}
 function zm(){menu(X,Y,[{t:'← Назад',keep:1,f:wm},'-',{t:'На передний план',k:'Ctrl+Shift+↑',f:function(){zmove('front')}},{t:'Выше',k:'Ctrl+↑',f:function(){zmove('up')}},{t:'Ниже',k:'Ctrl+↓',f:function(){zmove('down')}},{t:'На задний план',k:'Ctrl+Shift+↓',f:function(){zmove('back')}}])}
 function wm(){menu(X,Y,[{t:'Копировать',k:'Ctrl+C',f:copyW},{t:'Вставить',k:'Ctrl+V',dis:!clip,f:function(){paste(at)}},{t:'Дублировать',f:function(){clip=cl(L[sel]);paste()}},{t:'Переименовать',k:'F2',f:renameSel},{t:'Порядок  ▸',keep:1,f:zm},{t:'Настройки виджета',f:function(){openWS(sel)}},'-',{t:'Удалить',k:'Delete',f:delSel}])}
 if(t){selectFast(+t.dataset.i);wm()}
 else root()};
document.addEventListener('pointerdown',function(e){if(!e.target.closest('#cm'))hideMenu()});
document.addEventListener('keydown',function(e){if(e.key=='Escape'){hideMenu();closeM()}});
function tog(id,key,fn){var b=$(id);b.classList.toggle('on',!!TP[key]);b.setAttribute('aria-pressed',!!TP[key]);b.onclick=function(){var v=!this.classList.contains('on');this.classList.toggle('on',v);this.setAttribute('aria-pressed',v);TP[key]=v;saveTP();fn(v)}}
tog('#tp','pv',function(v){pv=v;draw()});tog('#ts','sn',function(v){sn=v});tog('#tg','gr',function(v){cv.classList.toggle('ng',!v)});cv.classList.toggle('ng',!TP.gr);
$('#sc').oninput=function(){hist('sc');var l=L[sel],f=this.value/100;l.s=+this.value;l.w=l.bw*f;l.h=l.bh*f;clamp(l);dirty(1);draw()};
$('#op').oninput=function(){hist('op');L[sel].o=+this.value;dirty(1);draw()};
$('#px').oninput=function(){hist('px');L[sel].x=this.value/RX();clamp(L[sel]);dirty(1);draw()};
$('#py').oninput=function(){hist('py');L[sel].y=this.value/RY();clamp(L[sel]);dirty(1);draw()};
for(var k=0;k<9;k++){(function(k){var b=document.createElement('button');b.title='Угол или центр кадра';
 b.onclick=function(){hist();var l=L[sel],ax=k%3,ay=(k-ax)/3,m=2.5;
  l.x=ax==0?m:ax==1?(100-l.w)/2:100-l.w-m;l.y=ay==0?m:ay==1?(100-l.h)/2:100-l.h-m;clamp(l);dirty(1);draw()};
 $('#an').appendChild(b)})(k)}
$('#dup').onclick=function(){clip=cl(L[sel]);paste()};
$('#fqs').oninput=function(){var l=L[sel],k=l&&fqKey(l);if(!k)return;hist('fqz');
 if(k.wd&&k.wd.migrate)l.c=k.wd.migrate(l.c);l.c[k.key]=+this.value;$('#fqsv').textContent=this.value+'%';dirty(1);draw()};
$('#fqo').oninput=function(){$('#op').value=this.value;$('#op').oninput()};
$('#fqu').onclick=function(){zmove('up')};$('#fqd').onclick=function(){zmove('down')};
$('#fqc').onclick=$('#dup').onclick;$('#fqx').onclick=delSel;$('#fqw').innerHTML=GEAR;$('#fqw').onclick=function(){openWS(sel)};
$('#fqg').onpointerdown=function(e){if(e.button)return;e.preventDefault();var b=$('#fq'),sr=b.parentNode.getBoundingClientRect(),dx=e.clientX-sr.left-b.offsetLeft,dy=e.clientY-sr.top-b.offsetTop;this.setPointerCapture(e.pointerId);
 this.onpointermove=function(m){FQ.x=m.clientX-sr.left-dx;FQ.y=m.clientY-sr.top-dy;fqPos()};this.onpointerup=function(){this.onpointermove=null}};
$('#fqg').ondblclick=function(){FQ.x=FQ.y=null;fqPos()};
tog('#tq','fq',function(){fqPos()});
if(window.ResizeObserver)new ResizeObserver(function(){fqPos()}).observe(cv);
$('#del').onclick=delSel;
$('#rs').onclick=function(){hist();var l=L[sel];l.x=l.x0;l.y=l.y0;dirty(1);draw()};
// Свой фон кадра (только для удобства настройки, в OBS фон прозрачный)
function setBg(){var o=S.ov[S.cur],u=o.bg,on=!!u&&o.bgOn!==false;cv.style.backgroundImage=on?'url("'+u+'")':'';cv.style.backgroundSize=on?'cover':'';cv.style.backgroundPosition=on?'center':'';
 $('#bgo').checked=o.bgOn!==false;$('#tbo').classList.toggle('on',on);$('#tbo').setAttribute('aria-pressed',on);$('#tbl').textContent=!u?'Фон: нет':on?'Фон: вкл':'Фон: выкл'}
function pickBg(){$('#bgf').click()}
function flipBg(){var o=S.ov[S.cur];if(!o.bg){flash('Сначала загрузите фон');setBg();return}o.bgOn=o.bgOn===false;setBg();dirty(1)}
$('#tbg').onclick=pickBg;$('#bgu').onclick=pickBg;$('#tbo').onclick=flipBg;$('#bgo').onchange=flipBg;
$('#bgf').onchange=function(){var f=this.files[0];if(!f)return;var r=new FileReader();r.onload=function(){S.ov[S.cur].bg=r.result;S.ov[S.cur].bgOn=true;setBg();dirty(1);flash('Фон загружен')};r.readAsDataURL(f);this.value=''};
// Сцены
function obsLink(i){var b=SA.overlayBase();return b?b+slugFor(i):null}
// В поле ссылки — только адрес или короткое «сервер не запущен»; подробная причина — в подсказке (title)
function upUrl(){var u=obsLink(S.cur),e=$('#ul');e.textContent=u||(SA.server?'Сервер для OBS не запущен':'…');e.title=u?u:(SA.server?SA.noServer():'')}
function renderTabs(){var t=$('#tabs');t.innerHTML='';S.ov.forEach(function(o,i){var b=document.createElement('div');b.className='tab'+(i==S.cur?' on':'');b.textContent=o.name||'Без названия';b.title=o.name||'Без названия';b.onclick=function(){load(i)};t.appendChild(b)});
 var n=document.createElement('div');n.className='tab new';n.textContent='+ Новая сцена';n.onclick=function(){S.ov.push({name:'Сцена '+(S.ov.length+1),layers:mk()});dirty(1);load(S.ov.length-1)};t.appendChild(n)
 var on=t.querySelector('.tab.on');if(on&&on.scrollIntoView)on.scrollIntoView({block:'nearest',inline:'nearest'})}
// колесо мыши над рядом вкладок листает его по горизонтали (иначе первые сцены не найти без полосы прокрутки)
$('#tabs').addEventListener('wheel',function(e){var t=this;if(t.scrollWidth<=t.clientWidth||Math.abs(e.deltaX)>Math.abs(e.deltaY))return;t.scrollLeft+=e.deltaY;e.preventDefault()},{passive:false});
function load(i){HU=[];HR=[];S.cur=i;L=fix(S.ov[i].layers);sel=-1;$('#on').value=S.ov[i].name;renderTabs();upUrl();setBg();rsC=false;applyRes();draw()}
$('#on').oninput=function(){S.ov[S.cur].name=this.value;renderTabs();upUrl();dirty(1)};
// Ссылка сцены для OBS строится из названия (slugFor). Переименование или удаление сцены меняет ссылку —
// предупреждаем, чтобы стример обновил источник в OBS. Пустое название не принимаем: возвращаем прежнее.
function allSlugs(){return S.ov.map(function(o,i){return slugFor(i)})}
var nm0=null,sl0=null;
$('#on').addEventListener('focus',function(){nm0=S.ov[S.cur].name;sl0=slugFor(S.cur)});
$('#on').addEventListener('change',function(){
 if(!this.value.trim()){S.ov[S.cur].name=nm0||('Сцена '+(S.cur+1));this.value=S.ov[S.cur].name;renderTabs();upUrl();flash('Название сцены не может быть пустым');return}
 if(sl0!==null&&slugFor(S.cur)!==sl0)flash('Ссылка этой сцены для OBS изменилась. Скопируйте новую и обновите её в источнике OBS');
 sl0=slugFor(S.cur)});
$('#ds').onclick=function(){var o=cl(S.ov[S.cur]);o.name+=' (копия)';S.ov.push(o);dirty(1);load(S.ov.length-1)};
var dt=0;$('#dl').onclick=function(){var b=this;if(S.ov.length<2){b.textContent='Нужна хотя бы одна сцена';setTimeout(function(){b.textContent='Удалить сцену'},1800);return}
 if(!dt){b.textContent='Точно удалить?';dt=setTimeout(function(){dt=0;b.textContent='Удалить сцену'},3000);return}
 clearTimeout(dt);dt=0;b.textContent='Удалить сцену';var before=allSlugs();before.splice(S.cur,1);S.ov.splice(S.cur,1);dirty(1);load(Math.max(0,S.cur-1))
 var after=allSlugs(),moved=S.ov.filter(function(o,i){return after[i]!==before[i]}).map(function(o){return '«'+(o.name||'Без названия')+'»'});
 if(moved.length)flash('Сцена удалена. У '+(moved.length>1?'сцен ':'сцены ')+moved.join(', ')+' изменилась ссылка для OBS — обновите её в источнике OBS')};
$('#cp').onclick=function(){var b=this,u=obsLink(S.cur);if(!u){flash(SA.noServer());return}SA.api.copyText(u).then(function(){b.textContent='Скопировано';setTimeout(function(){b.textContent='Копировать ссылку'},1500)},function(e){flash(e.message)})};
// Пресеты
function renderPop(){var p=$('#pop'),all=BP.concat(S.pr),h='<h2>Пресеты раскладки</h2><p class="sub" style="margin-bottom:8px">Применяются к сцене «'+esc(S.ov[S.cur].name)+'»</p>';
 all.forEach(function(x,i){h+='<div class="row"><span>'+esc(x.n)+(x.b?' <span class="tag">готовый</span>':'')+'</span><span class="b"><button data-a="ap" data-i="'+i+'">Применить</button>'+(x.b?'':'<button data-a="rm" data-i="'+i+'" aria-label="Удалить пресет">×</button>')+'</span></div>'});
 h+='<hr><div class="b"><input type="text" id="pn" placeholder="Название пресета"><button class="pri" data-a="sv">Сохранить</button></div><p class="sub" style="margin-top:6px">Сохраняется текущая раскладка слоёв</p>';p.innerHTML=h}
$('#pb').onclick=function(e){e.stopPropagation();renderPop();$('#pop').classList.toggle('on')};
$('#pop').onclick=function(e){e.stopPropagation();var a=e.target.dataset.a,i=+e.target.dataset.i,all=BP.concat(S.pr);
 if(a=='ap'){hist();S.ov[S.cur].layers=fix(cl(all[i].layers));L=S.ov[S.cur].layers;sel=-1;dirty(1);draw();$('#pop').classList.remove('on')}
 if(a=='rm'){S.pr.splice(i-BP.length,1);persist();renderPop()}
 if(a=='sv'){S.pr.push({n:$('#pn').value.trim()||'Пресет '+(S.pr.length+1),layers:cl(L)});persist();renderPop()}};
document.addEventListener('click',function(){$('#pop').classList.remove('on')});
function saveAll(){persist();dirty(0);flash('Изменения применены')}
$('#sv').onclick=saveAll;$('#sv2').onclick=saveAll;$('#sv3').onclick=saveAll;
// Вкладка «Настройки виджетов»: настройки + предпросмотр
var pvBg='chk',ACC={'Оранжевый':'#ff7a1a','Фиолетовый':'#8b5cf6','Белый':'#f5f3f9'},
FS={'Часы':'min(6cqw,15cqh)','Счётчик зрителей':'min(5cqw,14cqh)','Свой текст':'min(5cqw,14cqh)','Цель донатов':'min(4cqw,13cqh)','Последний донат':'min(3.6cqw,9cqh)','Донаты':'min(4cqw,9cqh)','Алерты Twitch':'min(4cqw,12cqh)'};
function gv(l,k){var d=(WS[l.k]||[]).filter(function(f){return f[0]==k})[0],v=l.c[k];return v===undefined?(d?d[3]:undefined):v}
var BPAL=[{n:'Оранжевый',c:'#ff7a1a',b:1},{n:'Фиолетовый',c:'#8b5cf6',b:1},{n:'Белый',c:'#f5f3f9',b:1}];
function PAL(){return BPAL.concat(S.pal)}
function colorOf(v){return ACC[v]||(/^#[0-9a-f]{6}$/i.test(v)?v:'#ff7a1a')}
function colorCtl(l,key,w){w.className='cc';
 function set(c,rebuild){hist('w'+key);l.c[key]=c;dirty(1);if(rebuild)ui();else mark(c)}
 function mark(c){w.querySelector('.hx').value=c;w.querySelectorAll('.swc').forEach(function(x){x.classList.toggle('on',x.dataset.c.toLowerCase()==c.toLowerCase())})}
 function ui(){var cur=colorOf(gv(l,key));
  w.innerHTML='<div class="fl" style="margin:0 0 6px">Цвет акцента</div><div class="sws">'+PAL().map(function(p,i){return'<span class="swc'+(p.c.toLowerCase()==cur.toLowerCase()?' on':'')+'" data-c="'+p.c+'" style="background:'+p.c+'" title="'+esc(p.n)+'">'+(p.b?'':'<em data-x="'+i+'" title="Удалить из пресетов">×</em>')+'</span>'}).join('')+'</div>'
   +'<div class="row2" style="margin-top:10px"><input type="color" class="cp" value="'+cur+'" aria-label="Свой цвет"><input type="text" class="hx" value="'+cur+'" maxlength="7" aria-label="Код цвета"><span class="mu" style="font-size:12px">свой цвет</span></div>'
   +'<div class="row2" style="margin-top:8px"><input type="text" class="cn" placeholder="Название пресета"><button class="sv">Сохранить</button></div>'
   +'<button class="all" style="margin-top:8px;width:100%">Применить ко всем виджетам сцены</button>';
  w.querySelector('.cp').oninput=function(){set(this.value,false)};
  w.querySelector('.hx').onchange=function(){var v=this.value.trim();if(v[0]!='#')v='#'+v;if(/^#[0-9a-f]{6}$/i.test(v))set(v.toLowerCase(),true);else this.value=colorOf(gv(l,key))};
  w.querySelector('.sv').onclick=function(){var c=colorOf(gv(l,key)),n=w.querySelector('.cn').value.trim()||'Цвет '+(S.pal.length+1);
   if(PAL().some(function(p){return p.c.toLowerCase()==c.toLowerCase()})){flash('Такой цвет уже есть в пресетах');return}S.pal.push({n:n,c:c});persist();flash('Цвет сохранён в пресеты');ui()};
  w.querySelector('.all').onclick=function(){var c=colorOf(gv(l,key));hist();L.forEach(function(x){if((WS[x.k]||[]).some(function(f){return f[0]==key}))x.c[key]=c});dirty(1);flash('Цвет применён ко всем виджетам сцены')}}
 w.onclick=function(e){var x=e.target.dataset.x;if(x!==undefined){e.stopPropagation();S.pal.splice(+x-BPAL.length,1);persist();ui();return}var sw=e.target.closest('.swc');if(sw)set(sw.dataset.c,true)};
 ui()}
// Переименование виджетов
function inlineEdit(host,val,commit){var inp=document.createElement('input');inp.type='text';inp.value=val;inp.className='ie';host.textContent='';host.appendChild(inp);inp.focus();inp.select();var done=0;
 function fin(ok){if(done)return;done=1;commit(ok?inp.value.trim():null)}
 inp.onkeydown=function(e){e.stopPropagation();if(e.key=='Enter')fin(1);else if(e.key=='Escape')fin(0)};inp.onblur=function(){fin(1)};inp.onclick=inp.ondblclick=inp.onpointerdown=function(e){e.stopPropagation()}}
function renameL(l,v){if(v&&v!==l.n){hist('wn');l.n=v;dirty(1)}}
function renameSel(){var l=L[sel],h=document.querySelector('#layers .ch[data-i="'+sel+'"] span');if(l&&h)inlineEdit(h,l.n,function(v){renameL(l,v);draw()})}
function wvRename(i){var l=L[i],h=document.querySelector('#wvl .wli[data-i="'+i+'"] span');if(l&&h)inlineEdit(h,l.n,function(v){renameL(l,v);renderWV()})}
$('#nm').ondblclick=function(){var l=L[sel];if(l)inlineEdit(this,l.n,function(v){renameL(l,v);draw()})};
// Разрешение сцены
var STD=['1920x1080','1280x720','2560x1440','3840x2160','1080x1920'],rsC=false;
function RS(){var o=S.ov[S.cur];return o.res||(o.res={w:1920,h:1080})}
function RX(){return RS().w/100}function RY(){return RS().h/100}
function applyRes(){var r=RS(),k=r.w+'x'+r.h,c=rsC||STD.indexOf(k)<0;cv.style.setProperty('--ar',r.w/r.h);$('#rs0').value=c?'custom':k;$('#rc').hidden=!c;$('#rw').value=r.w;$('#rh').value=r.h}
function setRes(w,h){var r=RS();w=Math.max(320,Math.min(7680,Math.round(w)||1920));h=Math.max(320,Math.min(7680,Math.round(h)||1080));if(r.w==w&&r.h==h){applyRes();return}r.w=w;r.h=h;dirty(1);applyRes();draw();flash('Разрешение: '+w+' × '+h)}
$('#rs0').onchange=function(){if(this.value=='custom'){rsC=true;applyRes();$('#rw').focus();return}rsC=false;var p=this.value.split('x');setRes(+p[0],+p[1])};
$('#rw').onchange=$('#rh').onchange=function(){setRes($('#rw').value,$('#rh').value)};
function clockTxt(l){var d=new Date(),h=d.getHours(),a='';if(!gv(l,'h24')){a=h>=12?' PM':' AM';h=h%12||12}return pad(h)+':'+pad(d.getMinutes())+(gv(l,'sec')?':'+pad(d.getSeconds()):'')+a}
setInterval(function(){var e=$('#pvclk'),l=L&&L[sel];if(e&&l&&l.k=='Часы')e.textContent=clockTxt(l);
 if(pv)cv.querySelectorAll('.lyr .clk').forEach(function(c){var x=L[+c.closest('.lyr').dataset.i];if(x)c.textContent=clockTxt(x)})},1000);
function setView(v){if(v=='ed')TM=false;document.querySelector('.ov').classList.toggle('v2',v=='ws');$('#wsv').hidden=v!='ws';[].forEach.call($('#vw').children,function(b){b.classList.toggle('on',b.dataset.v==v)});if(v=='ws')renderWV();else draw()}
var TM=false;
function openWS(i){if(i!==undefined)sel=i;TM=false;setView('ws')}
function openTheme(){TM=true;setView('ws')}
$('#vw').onclick=function(e){if(e.target.dataset.v)setView(e.target.dataset.v)};
$('#ows').onclick=function(){openWS(sel)};
function applyPvBg(){var s=$('#pvs'),o=S.ov[S.cur];s.className='pvs '+pvBg;s.style.background='';
 if(pvBg=='scn')s.style.background=(o.bg&&o.bgOn!==false?'url("'+o.bg+'") center/cover,':'')+'linear-gradient(color-mix(in srgb,var(--bg),rgb(var(--am-rgb)) 7%),var(--bg))'}
function renderWV(){if(sel<0&&L.length)sel=0;var l=L[sel];$('#wvth').classList.toggle('on',TM);$('#wth').hidden=!TM;
 if(TM){[].forEach.call(document.querySelectorAll('#wvl .wli'),function(x){x.classList.remove('on')});$('#wvf').hidden=true;applyPvBg();$('#wvt').textContent='Общий стиль';renderTheme();rPV(false);return}
 $('#wvl').innerHTML=L.map(function(x,i){return'<div class="wli'+(i==sel?' on':'')+'" data-i="'+i+'"><span>'+esc(x.n)+'</span><small>'+Math.round(x.w*RX())+'×'+Math.round(x.h*RY())+'</small><button class="rn" data-r="'+i+'" title="Переименовать" aria-label="Переименовать">✎</button></div>'}).reverse().join('')||'<p class="mu">На сцене пока нет виджетов</p>';
 $('#wvf').hidden=!l;applyPvBg();
 if(!l){$('#pvb').hidden=true;$('#wvt').textContent='Нет виджетов';$('#wvz').textContent='';return}
 $('#wvt').textContent='Предпросмотр: '+l.n;$('#wn').value=l.n;$('#wo').value=l.o;$('#wov').textContent=l.o+'%';
 renderWS(l,$('#wsx'));rPV(false)}
$('#wvl').onclick=function(e){var r=e.target.dataset.r;if(r!==undefined){sel=+r;TM=false;renderWV();wvRename(+r);return}var d=e.target.closest('.wli');if(d&&(TM||+d.dataset.i!==sel)){sel=+d.dataset.i;TM=false;renderWV()}};
$('#wvth').onclick=function(){TM=true;renderWV()};
$('#oth').onclick=function(){openTheme()};
$('#wvl').ondblclick=function(e){var d=e.target.closest('.wli');if(d&&e.target.tagName!='INPUT'&&e.target.tagName!='BUTTON')wvRename(+d.dataset.i)};
$('#wva').onclick=function(){rCat();openM('cat')};
$('#wn').oninput=function(){var l=L[sel];hist('wn');l.n=this.value||'Виджет';var s=$('#wvl .wli.on span');if(s)s.textContent=l.n;$('#wvt').textContent='Предпросмотр: '+l.n;dirty(1)};
$('#wo').oninput=function(){hist('wo');L[sel].o=+this.value;$('#wov').textContent=this.value+'%';dirty(1)};
$('#wrs').onclick=function(){hist();L[sel].c={};L[sel].o=100;dirty(1);renderWV();flash('Настройки виджета сброшены')};
$('#wed').onclick=function(){setView('ed')};
$('#wpl').onclick=function(){rPV(true)};
$('#pbg').onclick=function(e){var b=e.target.dataset.b;if(!b)return;pvBg=b;[].forEach.call($('#pbg').children,function(x){x.classList.toggle('on',x.dataset.b==b)});applyPvBg()};
window.addEventListener('resize',function(){if(!$('#wsv').hidden)rPV(false)});
// Предпросмотр виджета на общем формате: рисуется в натуральный размер оверлея и уменьшается,
// поэтому пиксели в настройках совпадают с тем, что увидит OBS (mode 'obs': без размытия фона).
var PVW={c:null,t:[]};
function pvWidget(wd,l,host,rw,rh,sc,play){PVW.t.forEach(clearTimeout);PVW.t=[];if(PVW.off){PVW.off();PVW.off=null}if(PVW.c)PVW.c.destroy();host.textContent='';
 var W=SAW[wd.id],c=PVW.c=W.create(host,(wd.id=='goal'||wd.id=='viewers')&&wd.previewValues?wd.previewValues(RV(l,wd)):RV(l,wd),{mode:'obs',preview:true,w:rw,h:rh,k:sc});
 if(c.setGoal){if(play)W.demoSteps().forEach(function(x){PVW.t.push(setTimeout(function(){c.setGoal(x.goal)},x.at))});else c.setGoal(W.demo());return}
 if(c.setViewers){if(play)W.demoSteps().forEach(function(x){PVW.t.push(setTimeout(function(){c.setViewers(x.data)},x.at))});else c.setViewers(W.demo());return}
 if(c.setState){var lv=window.SA&&SA.musicLive?SA.musicLive():null;if(play||!lv){c.setState(W.demo());return}c.setState(lv);PVW.off=SA.bindPlayer?SA.bindPlayer(c):SA.onMusicLive(function(st){c.setState(st)});return}
 if(c.showSample){c.showSample(!!play);return}
 var all=W.demo?W.demo():[],real=window.SA&&SA.chatMessages?SA.chatMessages().slice(-40):[];
 if(!c.setMessages)return;
 if(!play){if(real.length){c.setMessages(real);PVW.off=SA.onChatLive(function(m){c.push(m)});return}c.setMessages(all);return}
 all.forEach(function(m,j){PVW.t.push(setTimeout(function(){c.push(m)},j*900))})}
function rPV(play){if(TM){pvTheme(play);return}pvThClear();var l=L[sel];if(!l)return;var b=$('#pvb'),st=$('#pvs'),rw=l.w*RX(),rh=l.h*RY(),sc=Math.min((st.clientWidth-48)/rw,(st.clientHeight-48)/rh,2.5);if(!(sc>0))sc=1;
 b.hidden=false;b.style.width=rw*sc+'px';b.style.height=rh*sc+'px';b.style.setProperty('--pa',colorOf(gv(l,'ac')));
 var i=$('#pvi'),z=(gv(l,'sz')||100)/100;i.style.opacity=l.o/100;var wd=window.SAW&&SAW.forKind(l.k);
 if(wd){i.style.fontSize='';pvWidget(wd,l,i,rw,rh,sc,play)}else{i.style.fontSize='calc('+(FS[l.k]||'min(3.4cqw,7cqh)')+'*'+z+')';i.innerHTML=pvHTML(l,play)}
 $('#wvz').textContent=Math.round(rw)+' × '+Math.round(rh)+' px'}
// «Общий стиль»: панель настроек и предпросмотр трёх образцов (чат, плеер, цель) с общим стилем поверх умолчаний виджетов
function renderTheme(){var b=$('#wthp');b.textContent='';
 SAW.panel.mount(b,SAW.theme.def,{get:function(){return S.theme},
  set:function(p){Object.assign(S.theme,p);dirty(1)},
  del:function(k){k.forEach(function(x){delete S.theme[x]});dirty(1)},
  preset:function(p){S.theme=SAW.theme.clean(p.values);dirty(1)},
  replace:function(c){S.theme=SAW.theme.clean(c);dirty(1)}})}
$('#wthr').onclick=function(){if(!Object.keys(S.theme).length)return;S.theme={};dirty(1);renderTheme();rPV(false);flash('Общий стиль очищен: виджеты выглядят как настроены в них')};
var PVT=[];
function pvThClear(){PVT.forEach(function(c){try{c.destroy()}catch(e){}});PVT=[]}
function pvTheme(play){if(PVW.c){PVW.c.destroy();PVW.c=null}PVW.t.forEach(clearTimeout);PVW.t=[];if(PVW.off){PVW.off();PVW.off=null}pvThClear();
 var b=$('#pvb'),st=$('#pvs'),i=$('#pvi'),VW=940,VH=440,sc=Math.min((st.clientWidth-48)/VW,(st.clientHeight-48)/VH,2);if(!(sc>0))sc=1;
 b.hidden=false;b.style.width=VW*sc+'px';b.style.height=VH*sc+'px';i.style.fontSize='';i.style.opacity=1;i.textContent='';
 [['chat',0,0,430,440],['player',460,0,480,120],['goal',460,150,480,150]].forEach(function(x){
  var wd=SAW.get(x[0]),W=SAW[x[0]],h=document.createElement('div');h.style.cssText='position:absolute;left:'+x[1]*sc+'px;top:'+x[2]*sc+'px;width:'+x[3]*sc+'px;height:'+x[4]*sc+'px';i.appendChild(h);
  var v=SAW.theme.resolve(wd,S.theme,{},true);if(x[0]=='chat')v.life=0;if(wd.previewValues)v=wd.previewValues(v);
  var c=W.create(h,v,{mode:'obs',preview:true,w:x[3],h:x[4],k:sc});PVT.push(c);
  if(c.setMessages)c.setMessages(W.demo());else if(c.setState)c.setState(W.demo());else if(c.setGoal)c.setGoal(W.demo());else if(c.setViewers)c.setViewers(W.demo())});
 $('#wvz').textContent='Образцы'}
function pvHTML(l,play){var k=l.k,g=function(x){return gv(l,x)},A={'Плавно':'f','Снизу':'u','Слева':'l','Без анимации':'n'},an=play?' a-'+(A[g('an')]||'f'):'',
 T=function(){return'<i class="tmr" style="'+(play?'animation:tm '+(g('dur')||6)+'s linear forwards':'width:100%')+'"></i>'},
 sn=function(){return'<span class="sn">'+(g('snd')?'Звук включён':'Без звука')+'</span>'};
 if(k=='Плеер'){var st={'Капсула':'s1','Плоский':'s2','Тёмный':'s3'}[g('st')]||'s1';return'<div class="pc '+st+'"><div class="row2">'+(g('cover')?'<div class="cv2"></div>':'')+'<div class="gr1"><b>'+esc(l.t)+'</b><small>'+esc(l.u)+'</small><div class="bar2"><i></i></div></div></div></div>'}
 if(k=='Донаты')return'<div class="pc'+an+'"><b>'+esc(l.t)+'</b><small>Спасибо за стрим!</small>'+(g('min')>0?'<small>Показываются донаты от '+g('min')+' ₽</small>':'')+sn()+T()+'</div>';
 if(k=='Тосты'){var ts=['Привет, mint_fox!','Трек добавлен в очередь','Спасибо за рейд, from_north','Аукцион начался','Получен новый донат','Колесо запущено','Проверка связи','Новый подписчик'],n=g('max'),o='';for(var j=0;j<n;j++)o+='<div class="pc tt'+an+'" style="animation-delay:'+(play?j*.15:0)+'s">'+ts[j]+(j==n-1?T():'')+'</div>';return'<div class="stk">'+o+'</div>'}
 if(k=='Чат'){var ls=[['mint_fox','Привет всем!',0],['FoxBot','Добро пожаловать на стрим!',1],['Tysune_42','Классный трек',0],['from_north','!song Nightcall',0],['FoxBot','Трек добавлен в очередь',1],['Фоксяндрия','Спасибо за стрим!',0],['mint_fox','Когда аукцион?',0],['FoxBot','Аукцион скоро начнётся',1]];
  return'<div class="pc chl">'+ls.filter(function(x){return!(g('bots')&&x[2])}).map(function(x){return'<div><b style="color:var(--pa)">'+x[0]+'</b> '+x[1]+'</div>'}).join('')+'</div>'}
 if(k=='Аукцион'){var lo=[['Dark Souls III',1200],['Hades II',780],['Celeste',310],['Hollow Knight',250],['Outer Wilds',120],['Cuphead',90]].slice(0,g('top'));
  return'<div class="pc"><div class="row2" style="justify-content:space-between"><b>Аукцион</b>'+(g('tm')?'<span class="num">12:40</span>':'')+'</div>'+lo.map(function(x){return'<div class="lt"><div class="row2" style="justify-content:space-between"><span>'+x[0]+'</span><span class="num">'+x[1]+'</span></div><div class="bar2"><i style="width:'+Math.round(x[1]/12)+'%"></i></div></div>'}).join('')+'</div>'}
 if(k=='Колесо')return'<div class="whw"><div class="wh'+(play?' sp':'')+'" style="--r:'+Math.floor(1440+Math.random()*360)+'deg"></div><i class="pt"></i><span class="sn" style="position:absolute;right:.8em;bottom:.6em">'+(g('snd')?'Звук включён':'Без звука')+'</span></div>';
 if(k=='Последний донат'){var d=[['Фоксяндрия Неозможная',3850],['mint_fox',500],['Tysune_42',300],['from_north',150],['kit_fox',100]].slice(0,g('cnt'));
  return'<div class="pc"><small>Последний донат</small>'+d.map(function(x){return'<div class="row2" style="justify-content:space-between"><b>'+x[0]+'</b><span class="num">'+x[1]+' ₽</span></div>'}).join('')+'</div>'}
 if(k=='Алерты Twitch')return'<div class="pc'+an+'"><small>Новый фоллоу</small><b>mint_fox</b>'+sn()+T()+'</div>';
 if(k=='Часы')return'<div class="pc ctr"><b id="pvclk" class="num" style="font-size:2.4em">'+clockTxt(l)+'</b></div>';
 if(k=='Счётчик зрителей')return'<div class="pc ctr"><div class="row2">'+(g('ic')?'<i class="eye"></i>':'')+'<b style="font-size:1.8em">128</b></div><small>Зрителей сейчас</small></div>';
 if(k=='Свой текст')return'<div class="pc ctr"><b style="font-size:1.6em">'+esc(g('txt')||'')+'</b></div>';
 return'<div class="pc"><b>'+esc(l.t)+'</b><small>'+esc(l.u)+'</small></div>'}
// Окно стримера
var don=0,secs=5047,pr=0,dur=0,tg={},
evs=[],
msgs=[];
function pad(n){return('0'+n).slice(-2)}
function mm(n){return pad(n/60|0)+':'+pad(n%60)}
function hm(){var d=new Date();return pad(d.getHours())+':'+pad(d.getMinutes())}
// Музыка: ни очереди, ни времени здесь нет — всё берётся из SA.mq (songbus.js), то есть из Rust и настоящего плеера.
// Строка ленты событий: значок цвета события, подпись типа и текст, время справа. Тот же вид у «Обзора» (там разметка статичная).
var EVT={'донат':['don','<circle cx="12" cy="12" r="9"/><path d="M12 7v10M9 10h4.5a1.5 1.5 0 010 3H9.5a1.5 1.5 0 000 3H15"/>'],
'рейд':['raid','<path d="M5 21V4M5 4h12l-2 4 2 4H5"/>'],
'трек':['trk','<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/>'],
'аукцион':['auc','<path d="M12 3l2.6 5.6 6 .8-4.4 4.1 1.1 6L12 16.6 6.7 19.5l1.1-6L3.4 9.4l6-.8z"/>'],
'ставка':['auc','<path d="M12 3l2.6 5.6 6 .8-4.4 4.1 1.1 6L12 16.6 6.7 19.5l1.1-6L3.4 9.4l6-.8z"/>'],
'колесо':['whl','<circle cx="12" cy="12" r="9"/><path d="M12 3v18M3 12h18"/>']};
function evRow(t,x,tm){var d=EVT[t]||['def','<path d="M6 8a6 6 0 0112 0c0 7 3 8 3 8H3s3-1 3-8M10 20a2 2 0 004 0"/>'];
 return'<div class="evi t-'+d[0]+'"><i class="evi-ic"><svg viewBox="0 0 24 24" aria-hidden="true">'+d[1]+'</svg></i><div class="evi-b"><span class="evi-k">'+esc(t)+'</span><span class="evi-t">'+esc(x)+'</span></div><span class="evi-time">'+esc(tm)+'</span></div>'}
function rEv(){var h=evs.length?evs.map(function(e){return evRow(e[0],e[1],e[2])}).join(''):'<p class="mu evi-empty">Событий пока нет. Донаты, рейды и заказы треков появятся здесь.</p>';$('#ev').innerHTML=h;var hm2=document.getElementById('evHome');if(hm2)hm2.innerHTML=h}
 function ev(t,x,q){evs.unshift([t,x,hm()]);rEv();if(!q)flash(x)}
function rCh(){if(window.SA&&SA.chatRender)SA.chatRender()}
function mqName(t){if(!t)return '';if(t.title&&t.title.indexOf('Видео YouTube ')!==0)return t.title;var m=SA.mq.get().meta&&t.videoId&&SA.mq.get().meta[t.videoId];return m&&m.title?m.title:t.title||'Видео YouTube'}
function mqBy(t){var a=[];if(t&&t.author)a.push(t.author);if(t&&t.who&&t.who!=='Стример')a.push('заказал '+t.who);return a.join(' · ')}
function mqTr(n){var m=n%100,k=n%10;return m>10&&m<15?'треков':k===1?'трек':k>1&&k<5?'трека':'треков'}
function rPr(){var d=SA.mq.dur(),p=SA.mq.pos(),has=!!SA.mq.get().now,w=d>0?Math.min(100,p/d*100):0,cur=mm(p/1000|0),tot=d>0?mm(d/1000|0):'—';
 $('#pbar').style.width=w+'%';$('#pt').textContent=has?cur+' / '+tot:'—';
 var ob=$('#ovBar');if(ob){ob.style.width=w+'%';$('#ovCur').textContent=has?cur:'00:00';$('#ovDur').textContent=has?tot:'—'}}
function mqPauseUi(){var p=SA.mq.isPaused(),has=!!SA.mq.get().now,lab=p?'Продолжить музыку':'Пауза музыки';
 [document.querySelector('#stream [data-id="pause"]'),$('#ovPause')].forEach(function(b){if(!b)return;b.classList.toggle('on',p);b.disabled=!has;b.setAttribute('aria-label',lab);b.title=lab;var sr=b.querySelector('.sr');if(sr)sr.textContent=lab})}
function rNP(){var s=SA.mq.get(),q=s.now,t=q?mqName(q):'Очередь пуста',b=q?(mqBy(q)||'YouTube'):'Добавьте трек в разделе «Музыка»',n=s.queue.length+(q?1:0);
 $('#npt').textContent=t;$('#nps').textContent=b;$('#ovT').textContent=t;$('#ovS').textContent=b;
 $('#nxt').innerHTML=s.queue.slice(0,3).map(function(x){return'<div class="row"><span>'+esc(mqName(x))+'</span><span class="mu">'+esc(x.who||'')+'</span></div>'}).join('');
 $('#qn').textContent=n;$('#ovQn').textContent=n+' '+mqTr(n);mqPauseUi();rPr()}
var npSig='';SA.mq.onChange(function(s){var p=s.playback,sg=JSON.stringify([s.now&&[s.now.id,s.now.title,s.now.author,s.now.who],s.queue.map(function(x){return[x.id,x.title]}),p&&p.status]);if(sg!==npSig){npSig=sg;rNP()}else rPr()});
var ACT={skip:function(){var n=SA.mq.get().now;SA.mq.skip();if(n)ev('трек','Пропущен: '+mqName(n),1)},
 clear:function(){var c=SA.mq.get().queue.length;SA.mq.clear();if(c)ev('трек','Очередь очищена',1)},
 wheel:function(){goPage('wheel');setTimeout(wheelSpin,150)},
 chat:function(){flash(SA.chatSendNote)}};
document.querySelectorAll('#stream [data-a],#stream [data-t]').forEach(function(b){if(b.dataset.k||b.dataset.a=='don')return;b.onclick=function(){if(b.dataset.a)ACT[b.dataset.a]();else{var p=b.dataset.t.split('|'),on=b.classList.toggle('on');if(b.dataset.id)tg[b.dataset.id]=on;b.querySelector('b').textContent=on?p[0]:p[1];if(b.hasAttribute('aria-label')){b.setAttribute('aria-label',on?p[0]:p[1]);b.title=on?p[0]:p[1]}ev('hub',on?p[2]:p[3])}}});
// кнопки музыки: настоящие команды плееру (перекрывают общий обработчик выше), одинаково в «Окне стримера» и «Обзоре»
(function(){var pb=document.querySelector('#stream [data-id="pause"]'),dl=document.querySelector('#stream [data-id="delnow"]');
 if(pb)pb.onclick=function(){SA.mq.toggle()};if(dl)dl.onclick=function(){SA.mq.removeNow()};
 var m={ovPause:SA.mq.toggle,ovSkip:ACT.skip,ovDel:SA.mq.removeNow,ovClear:ACT.clear};
 Object.keys(m).forEach(function(id){var b=$('#'+id);if(b)b.onclick=function(){m[id]()}})})();
SA.quick.bind(g_alerts());
function g_alerts(){return document.querySelector('#dash .mod[data-id="alerts"]')}
// тестовый донат: запись в журнал делает Rust, сюда приходит событие (так же оно приходит и в вынесенное окно)
SA.api.onEventsNew(function(p){if(!p||!p.item)return;if(p.totals){var dt=Number(p.totals.donations).toLocaleString('ru-RU')+' ₽';$('#dn').textContent=dt;var d2=document.getElementById('dnHome');if(d2)d2.textContent=dt}p.item.kind==='note'&&/^Связь с чатом/.test(p.item.text)?ev('связь',p.item.text,1):ev(p.item.kind==='reward'||p.item.kind==='note'?'баллы':p.item.kind==='follow'?'фоллоу':'донат',p.item.text)});
$('#pvol').oninput=function(){$('#pvl').textContent=this.value+'%';SA.mq.volume(+this.value)};
$('#pvol').onchange=function(){SA.mq.volume(+this.value,true)};
SA.mq.onChange(function(s){var p=$('#pvol'),v=s.volume;if(p&&typeof v==='number'&&document.activeElement!==p){p.value=v;$('#pvl').textContent=v+'%'}});
function send(){flash(SA.chatSendNote)}
$('#cs').onclick=send;$('#ci').onkeydown=function(e){if(e.key=='Enter')send()};
function renderScenes(){$('#scl').innerHTML=S.ov.map(function(o,i){return'<div class="row"><span>'+esc(o.name)+' <span class="mu">/overlay/'+slugFor(i)+'</span></span><button data-u="'+i+'">Копировать</button></div>'}).join('')}
$('#scl').onclick=function(e){if(e.target.dataset.u!==undefined){var u=obsLink(+e.target.dataset.u);if(!u){flash(SA.noServer());return}SA.api.copyText(u).then(function(){flash('Ссылка скопирована')},function(x){flash(x.message)})}};
// Раскладка окна стримера (этап 2): дерево панелей, границы и докинг живут в js/layout.js, здесь связка с остальной программой.
// DS — то, что хранит Rust (layout.json): прежние поля {order, span, hidden} и дерево панелей tree (этап 3). Если дерева в файле нет
// (файл из прежних версий) или оно испорчено, оно строится из order/span/hidden. Живое дерево — в SA.layout, в DS.tree оно попадает при сохранении.
var DD={order:['stats','player','alerts','chat','auction','events','mixer','systems','scenes'],span:{stats:6,player:3,alerts:3,auction:3,chat:3,events:3,mixer:3,systems:3,scenes:3}},g=$('#dash'),DS=cl(DD);
DS.hidden=[];
// Нижние пределы размера блока (в компактном виде, px; см. «компактный вид» в конце app.css) и желаемая высота при просторном окне.
var DMIN={stats:{w:300,h:76},player:{w:260,h:178},alerts:{w:260,h:94},auction:{w:260,h:84},chat:{w:260,h:140},events:{w:240,h:110},mixer:{w:260,h:110},systems:{w:260,h:94},scenes:{w:260,h:96}},
 DPREF={stats:{h:100},player:{h:250},alerts:{h:110},auction:{h:110},chat:{h:260},events:{h:260},mixer:{h:230},systems:{h:110},scenes:{h:140}},ROWSPAN={player:2};
// Раскладку хранит Rust (layout.json в папке данных). Сначала рисуется раскладка по умолчанию, через мгновение — сохранённая.
function saveDash(){DS.tree=SA.layout.getTree();return SA.api.dashLayoutSave(DS).then(function(l){if(l&&l.order)DS=l;return l})}
SA.api.dashLayoutGet().then(function(r){
 var l=r&&r.layout,old=null;
 if(r&&!r.saved&&SA.api.inApp){
  // раскладка из прежних версий (localStorage) переносится один раз
  try{old=JSON.parse(localStorage.getItem('ffla-dash'))}catch(e){}
  if(old&&old.order){DS=old;DS.hidden=DS.hidden||[];applyDash();saveDash().then(function(){applyDash();try{localStorage.removeItem('ffla-dash')}catch(e){}},function(e){flash('Не удалось перенести раскладку: '+e.message)});return}
 }
 if(l&&l.order){DS=l;DS.hidden=DS.hidden||[];applyDash()}
},function(e){flash('Не удалось прочитать раскладку: '+e.message)});
// Строит дерево панелей из прежних полей DS (нет сохранённого дерева, «Сбросить»). Убранные кнопкой «Блоки» блоки в дерево не попадают.
function dashFromLegacy(){DD.order.forEach(function(id){if(DS.order.indexOf(id)<0)DS.order.push(id)});return SA.layout.fromLegacy(DS.order,DS.span,DS.hidden,ROWSPAN)}
// Ставит раскладку из DS: сохранённое дерево, а если его нет или оно негодное — построенное из старых полей.
// Видимый блок, которого в сохранённом дереве не хватает (например, добавленный в новой версии), встаёт рядом с самой большой панелью.
function applyDash(){
 var t=DS.tree?SA.layout.sanitize(DS.tree):null;
 DS.hidden.forEach(function(id){if(t)t=SA.layoutCore.detach(t,id)});   // убранного блока в дереве быть не должно (Rust это тоже чистит)
 if(!t){SA.layout.setTree(dashFromLegacy());return}
 SA.layout.setTree(t);
 DD.order.forEach(function(id){if(DS.hidden.indexOf(id)<0&&!SA.layout.isShown(id))SA.layout.addBlock(id)})}
g.querySelectorAll('.mod').forEach(function(m){var h=document.createElement('div');h.className='mh';
 h.innerHTML='<h2>'+m.dataset.title+'</h2><span class="mhr"><button class="po" data-po aria-label="Вынести в отдельное окно" title="Вынести в отдельное окно"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2"><path d="M14 4h6v6M20 4l-8 8M18 14v5a1 1 0 01-1 1H5a1 1 0 01-1-1V7a1 1 0 011-1h5"/></svg></button><span class="ctl"><button data-rm aria-label="Убрать блок">×</button><span>⠿</span></span></span>';m.insertBefore(h,m.firstChild)});
var TT={},DM={};g.querySelectorAll('.mod').forEach(function(m){TT[m.dataset.id]=m.dataset.title;DM[m.dataset.id]=m});
SA.layout.init({el:g,mods:DM,titles:TT,min:DMIN,pref:DPREF});
function idOf(b){var m=b.closest('.mod');return m?m.dataset.id:b.closest('[data-id]').dataset.id}
function hideBlock(id){if(DS.hidden.indexOf(id)<0)DS.hidden.push(id);SA.layout.removeBlock(id)}
g.onclick=function(e){var po=e.target.closest('button[data-po]');if(po){popOut(idOf(po));return}var rm=e.target.closest('button[data-rm]');if(rm){var id=idOf(rm);hideBlock(id);flash('Блок «'+TT[id]+'» убран. Вернуть его можно кнопкой «Блоки»')}};
var snap0=null;
function editOn(on){$('#de').textContent=on?'Готово':'Изменить раскладку';$('#dr').hidden=!on;$('#eb').hidden=!on;SA.layout.setEdit(on);if(on){snap0={ds:JSON.stringify(DS),tree:SA.layout.getTree()};flash('Тяните блок за заголовок, а границы между блоками — мышью. Бросьте блок на середину другого — получится вкладка. Границы прилипают к соседним линиям, Alt — без прилипания')}}
function applyEdit(){saveDash().then(function(){editOn(false);flash('Раскладка сохранена')},function(e){flash('Раскладка не сохранена: '+e.message)})}
$('#de').onclick=function(){if(g.classList.contains('edit'))applyEdit();else editOn(true)};
$('#ea').onclick=applyEdit;
$('#ec').onclick=function(){if(snap0){DS=JSON.parse(snap0.ds);SA.layout.setTree(SA.layout.sanitize(snap0.tree))}editOn(false);flash('Изменения отменены')};
// Готовые раскладки: «Стрим» — как у стримера из этапа 1 (плеер слева, алерты и аукцион справа, «Ссылки для сцен» убраны); «Только чат» — один чат;
// «Сбросить» — все девять блоков по умолчанию. Всё встаёт как обычная правка: можно «Отменить» или «Применить изменения».
var PRESETS={
 stream:{name:'Стрим',order:['stats','player','alerts','auction','chat','events','mixer','systems','scenes'],hidden:['scenes']},
 chat:{name:'Только чат',order:['chat'],hidden:['stats','player','alerts','auction','events','mixer','systems','scenes']}};
function usePreset(p){DS=cl(DD);DS.order=p.order.concat(DD.order.filter(function(id){return p.order.indexOf(id)<0}));DS.hidden=p.hidden.slice();delete DS.tree;applyDash()}
$('#dr').onclick=function(){DS=cl(DD);DS.hidden=[];delete DS.tree;applyDash();flash('Раскладка сброшена. Нажмите «Применить изменения», чтобы сохранить')};
$('#eb').onclick=function(e){var b=e.target.closest('button[data-pr]');if(!b)return;var p=PRESETS[b.dataset.pr];usePreset(p);flash('Раскладка «'+p.name+'». Нажмите «Применить изменения», чтобы сохранить')};
var BD={stats:'Зрители, фоллоу, донаты, очередь',player:'Трек, прогресс и кнопки музыки',alerts:'Тест доната, звук алертов, скрыть оверлей',auction:'Аукцион и колесо фортуны',chat:'Сообщения зрителей и ответ бота',events:'Донаты, рейды, треки',mixer:'Громкость программ',systems:'Twitch, OBS, донаты',scenes:'Ссылки на сцены для OBS'};
function rBlocks(){function row(id,a){return'<div class="row"><span><b>'+TT[id]+'</b><br><span class="mu">'+BD[id]+'</span></span><button data-b="'+id+'"'+(a?'':' class="pri"')+'>'+(a?'Убрать':'Добавить')+'</button></div>'}
 var ad=DD.order.filter(function(id){return DS.hidden.indexOf(id)<0}),no=DD.order.filter(function(id){return DS.hidden.indexOf(id)>=0});
 $('#bml').innerHTML='<h2>Добавленные</h2>'+(ad.map(function(id){return row(id,1)}).join('')||'<p class="mu">Пока пусто</p>')+'<h2 style="margin-top:16px">Не добавленные</h2>'+(no.map(function(id){return row(id,0)}).join('')||'<p class="mu">Все блоки уже на экране</p>')}
$('#db').onclick=function(){rBlocks();openM('bm')};
$('#bml').onclick=function(e){var id=e.target.dataset.b;if(!id)return;var i=DS.hidden.indexOf(id);if(i<0)hideBlock(id);else{DS.hidden.splice(i,1);SA.layout.addBlock(id)}rBlocks();if(!g.classList.contains('edit'))saveDash().then(null,function(e){flash('Раскладка не сохранена: '+e.message)})};
// Микшер: см. js/mixer.js (данные приходят из Rust)
// Панель свойств: по умолчанию свёрнута
function inspOpen(o){document.querySelector('.ov').classList.toggle('insp-off',!o);var b=$('#it');b.setAttribute('aria-expanded',o);b.title=o?'Свернуть панель свойств':'Показать панель свойств'}
$('#it').onclick=function(){inspOpen(document.querySelector('.ov').classList.contains('insp-off'))};
// Вынос блока окна стримера в отдельное окно: это настоящее окно программы (popout.html), данные оно берёт у Rust.
// Блок остаётся на месте скрытым, вместо него — заглушка «Вернуть сюда». Пока выносятся блоки, у которых уже есть данные в Rust.
var POK={chat:1,alerts:1};
function popBack(id){var ph=PO[id];if(!ph)return;delete PO[id];SA.layout.setPlaceholder(id,null);if(id=='chat')rCh();flash('Блок «'+TT[id]+'» вернулся в окно стримера')}
function popOut(id){
 if(id==='stream'){SA.api.popOut('stream').then(function(){flash('Окно стримера открыто в отдельном окне')},function(e){flash(e.message)});return}
 var m=g.querySelector('.mod[data-id="'+id+'"]');if(!m)return;
 if(!POK[id]){flash('Блок «'+TT[id]+'» пока нельзя вынести: в нём макетные данные. Вынос заработает вместе с его разделом');return}
 SA.api.popOut(id).then(function(){
  if(PO[id])return;   // окно уже было открыто — Rust просто вывел его вперёд
  var ph=document.createElement('div');ph.className='modph';
  ph.innerHTML='<h2>'+esc(m.dataset.title)+'</h2><p class="mu">Открыт в отдельном окне</p><button>Вернуть сюда</button>';
  ph.querySelector('button').onclick=function(){SA.api.popClose(id).then(null,function(e){flash(e.message);popBack(id)})};
  PO[id]=ph;SA.layout.setPlaceholder(id,ph);flash('Блок «'+m.dataset.title+'» открыт в отдельном окне')},function(e){flash(e.message)})}
SA.api.onPopClosed(function(id){popBack(id)});
$('#dp').onclick=function(){popOut('stream')};
rEv();rCh();rNP();renderScenes();applyDash();load(S.cur);

// Блоки «В разработке» (data-wip): содержимое недоступно и с клавиатуры (мышь закрыта стилем).
// Заголовок блока с кнопками «убрать» и «перетащить» остаётся рабочим. В режиме раскладки на блоке появляется кнопка «Скрыть блок».
// В режиме разработчика размытие можно отключить («Не размывать блоки»): тогда блоки обычные.
function wipApply(){var off=wipOff();document.documentElement.toggleAttribute('data-wip-off',off);
 document.querySelectorAll('[data-wip]').forEach(function(w){
  [].forEach.call(w.children,function(c){if(c.classList.contains('mh')||c.classList.contains('wipx'))return;c.inert=!off;if(off)c.removeAttribute('aria-hidden');else c.setAttribute('aria-hidden','true')});
  var po=w.querySelector(':scope>.mh .po');if(po){po.inert=!off;po.style.visibility=off?'':'hidden'}
  if(off)w.removeAttribute('title');else w.setAttribute('title','Этот блок пока в разработке');
  if(w.classList.contains('mod')&&!w.querySelector(':scope>.wipx')){var x=document.createElement('div');x.className='wipx';x.innerHTML='<span>В разработке</span><button type="button" data-rm>Скрыть блок</button>';w.appendChild(x)}})}
wipApply();

// Вынесенное окно стримера: сразу показываем страницу «Окно стримера» (меню слева скрыто)
if(window.__POP_STREAM){var psa=document.querySelector('#nav a[data-p="stream"]');if(psa)psa.click()}

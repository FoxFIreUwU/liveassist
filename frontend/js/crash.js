/* crash.js — «окно сбоя» с грустным лисом и проверка работоспособности (Режим разработчика).
   Ловит: ошибки JS, необработанные ошибки промисов, записи Rust в crash.log и аварийное закрытие прошлого запуска. */
(function(){
  'use strict';
  var KEY='ffla-running',ERRS=[],shown=false,seenLog=ls0('ffla-seen-log');
  function ls0(k){try{return localStorage.getItem(k)||'';}catch(e){return '';}}
  function ls(k,v){try{if(v===undefined)return localStorage.getItem(k);if(v===null)localStorage.removeItem(k);else localStorage.setItem(k,v);}catch(e){}return null;}
  function api(){return (window.SA&&window.SA.api)||{};}
  function esc(t){return String(t==null?'':t);}

  var back,body,pre,title,text;
  // Пользователь увидел журнал: очищаем его и запоминаем, чтобы окно не повторялось после перезапуска.
  function dismissLog(){
    if(seenLog) ls('ffla-seen-log',seenLog);
    return api().crashLogClear?api().crashLogClear().catch(function(){}):Promise.resolve();
  }
  function build(){
    if(back) return;
    back=document.createElement('div');back.className='crash-back';back.hidden=true;
    back.setAttribute('role','alertdialog');back.setAttribute('aria-modal','true');
    back.innerHTML='<div class="crash-box"><img src="assets/mascot/fox-sad.png" alt="Грустный лис" draggable="false">'+
      '<h2></h2><p></p><pre hidden></pre><div class="crash-btns">'+
      '<button type="button" class="pri" data-a="safe" hidden>Безопасный запуск</button>'+
      '<button type="button" data-a="normal" hidden>Обычный запуск</button>'+
      '<button type="button" class="pri" data-a="reload">Перезапустить окно</button>'+
      '<button type="button" data-a="copy">Копировать отчёт</button>'+
      '<button type="button" data-a="close">Закрыть</button></div></div>';
    document.body.appendChild(back);
    title=back.querySelector('h2');text=back.querySelector('p');pre=back.querySelector('pre');
    back.addEventListener('click',function(e){
      var a=e.target&&e.target.getAttribute&&e.target.getAttribute('data-a');
      if(a==='reload'){dismissLog().then(function(){location.reload();});}
      else if(a==='safe'){
        ls('ffla-safe','1');clean();dismissLog();
        if(window.__TAURI__&&api().safeModeEnter){e.target.disabled=true;e.target.textContent='Перезапуск…';
          api().safeModeEnter().then(function(r){if(r===false){e.target.textContent='Сохранено';text.textContent='Настройка сохранена. Закройте программу и запустите её снова вручную (в режиме разработки автоперезапуск недоступен).';}}).catch(function(err){ls('ffla-safe',null);e.target.disabled=false;e.target.textContent='Безопасный запуск';text.textContent='Не удалось: '+(err&&err.message||err);});}
        else location.reload();
      }
      else if(a==='normal'){back.hidden=true;shown=false;dismissLog();}
      else if(a==='copy'){var t=pre.textContent||title.textContent;var f=api().copyText;
        (f?f(t):navigator.clipboard.writeText(t)).then(function(){e.target.textContent='Скопировано';},function(){});}
      else if(a==='close'){back.hidden=true;shown=false;dismissLog();}
    });
    document.addEventListener('keydown',function(e){if(e.key==='Escape'&&back&&!back.hidden){back.hidden=true;shown=false;dismissLog();}});
  }
  function show(head,msg,details,mode){
    if(shown) return;
    if(!document.body){document.addEventListener('DOMContentLoaded',function(){show(head,msg,details,mode);});return;}
    build();shown=true;
    title.textContent=head;text.textContent=msg;
    pre.textContent=details||'';pre.hidden=!details;
    var launch=mode==='launch';
    [].forEach.call(back.querySelectorAll('[data-a]'),function(x){
      var a=x.getAttribute('data-a');
      x.hidden=launch?(a==='reload'||a==='close'):(a==='safe'||a==='normal');
    });
    back.hidden=false;
    var b=back.querySelector(launch?'[data-a=safe]':'[data-a=reload]');if(b)b.focus();
  }
  window.foxCrashShow=show;

  // 1. Ошибки JS: одна — молча в список, три за 10 секунд — окно.
  var times=[];
  function onErr(msg){
    ERRS.push(msg);if(ERRS.length>30)ERRS.shift();
    var n=Date.now();times.push(n);times=times.filter(function(t){return n-t<10000;});
    if(times.length>=3) show('В программе что-то пошло не так','Интерфейс несколько раз подряд выдал ошибку. Попробуйте перезапустить окно.',ERRS.slice(-5).join('\n'));
  }
  window.addEventListener('error',function(e){onErr((e.message||'ошибка')+(e.filename?' ('+String(e.filename).split('/').pop()+':'+e.lineno+')':''));});
  window.addEventListener('unhandledrejection',function(e){var r=e.reason;onErr('promise: '+esc(r&&r.message||r));});

  // 2. Rust записал панику в crash.log — спрашиваем журнал при запуске и раз в 10 секунд.
  function pollLog(first){
    if(!api().crashLogRead) return;
    api().crashLogRead().then(function(t){
      t=(t||'').trim();
      if(t&&t!==seenLog){
        seenLog=t;
        show('Приложение экстренно завершило работу','В работе программы случился сбой. Данные сохранены, но часть функций могла остановиться. Лучше перезапустить программу и отправить отчёт разработчику.',t);
      }
    }).catch(function(){});
  }

  // 3. Прошлый запуск не закрылся штатно (завис, убит, вылетел).
  // Главное окно раз в 5 с пишет «я жив». При штатном закрытии метка стирается; если при запуске
  // осталась старая метка (старше 15 с) — прошлый запуск оборвался. Окно стримера метку не трогает.
  var isPop=!!window.__POP_STREAM;
  var prev=parseInt(ls(KEY)||'0',10);
  var dirty=!isPop&&prev>0&&Date.now()-prev>15000;
  function beat(){ls(KEY,String(Date.now()));}
  function clean(){ls(KEY,null);}
  if(!isPop){beat();window.setInterval(beat,5000);window.addEventListener('pagehide',clean);}

  // 6. Безопасный режим: плашка внизу и окно выбора модулей.
  var sdlg=null;
  var PREVIEW_MODS=[{id:'server',name:'Сервер для OBS',desc:'Локальный сервер оверлея'},{id:'connections',name:'Подключения',desc:'Twitch, YouTube, донаты, MemeAlerts'},{id:'alerts',name:'Оповещения и оверлей',desc:'Алерты на стриме'},{id:'chat',name:'Чат и эмоуты',desc:'7TV, BetterTTV'},{id:'music',name:'Музыка из Windows',desc:'Виджет «Плеер»'},{id:'mixer',name:'Микшер',desc:'Громкость приложений'},{id:'vr',name:'VR-виджет',desc:'Автозапуск'}];
  function safeStatus(){
    if(window.__TAURI__&&api().safeModeStatus) return api().safeModeStatus();
    return Promise.resolve({safe:ls('ffla-safe')==='1',off:[],modules:PREVIEW_MODS});
  }
  function openSafe(st){
    if(sdlg) sdlg.remove();
    sdlg=document.createElement('div');sdlg.className='crash-back';
    var box=document.createElement('div');box.className='crash-box';box.style.textAlign='left';
    var h=document.createElement('h2');h.textContent=st.safe?'Безопасный режим':'Выключенные модули';h.style.textAlign='center';
    var p=document.createElement('p');p.style.textAlign='center';
    p.textContent=st.safe?'Сейчас всё выключено. Оставьте включёнными модули, которые хотите вернуть, а то, что могло вызвать сбой, выключите. Ваши настройки при этом не удаляются.':'Здесь можно вернуть выключенные модули или выключить другие. Изменения применятся после перезапуска.';
    box.appendChild(h);box.appendChild(p);
    var boxes=[];
    st.modules.forEach(function(m){
      var lb=document.createElement('label');lb.className='set-row';
      var t=document.createElement('span');t.className='set-t';
      var b=document.createElement('b');b.textContent=m.name;var d=document.createElement('span');d.className='mu';d.textContent=m.desc;
      t.appendChild(b);t.appendChild(d);
      var cb=document.createElement('input');cb.type='checkbox';cb.className='sw';cb.checked=(st.off||[]).indexOf(m.id)<0;cb.setAttribute('aria-label',m.name);
      cb._id=m.id;boxes.push(cb);lb.appendChild(t);lb.appendChild(cb);box.appendChild(lb);
    });
    var bt=document.createElement('div');bt.className='crash-btns';bt.style.marginTop='14px';
    var ok=document.createElement('button');ok.type='button';ok.className='pri';ok.textContent=st.safe?'Выйти из безопасного режима':'Применить и перезапустить';
    var no=document.createElement('button');no.type='button';no.textContent='Отмена';
    var msg=document.createElement('p');msg.style.cssText='margin:10px 0 0;text-align:center';
    bt.appendChild(ok);bt.appendChild(no);box.appendChild(bt);box.appendChild(msg);
    sdlg.appendChild(box);document.body.appendChild(sdlg);
    no.onclick=function(){sdlg.remove();sdlg=null;};
    ok.onclick=function(){
      var off=boxes.filter(function(c){return !c.checked;}).map(function(c){return c._id;});
      ok.disabled=true;ok.textContent='Перезапуск…';
      ls('ffla-safe',null);clean();
      if(window.__TAURI__&&api().safeModeExit){
        api().safeModeExit(off).then(function(r){if(r===false){ok.textContent='Сохранено';msg.textContent='Выбор сохранён. Закройте программу и запустите её снова вручную (в режиме разработки автоперезапуск недоступен).';}}).catch(function(err){ok.disabled=false;ok.textContent='Повторить';msg.textContent='Не удалось: '+(err&&err.message||err);if(st.safe)ls('ffla-safe','1');});
      }else location.reload();
    };
  }
  function safeBar(){
    safeStatus().then(function(st){
      var off=(st.off||[]).length;
      if(!st.safe&&!off) return;
      var bar=document.createElement('button');bar.type='button';bar.className='crash-safebar';
      bar.textContent=st.safe?'Безопасный режим · настроить и выйти':'Выключено модулей: '+off+' · настроить';
      bar.onclick=function(){openSafe(st);};
      document.body.appendChild(bar);
    }).catch(function(){});
  }

  // 5. Сторож: пока JS жив, раз в 3 с сообщаем Rust «я жив». Если JS зависнет, Rust это заметит (watchdog.rs).
  if(!isPop&&window.__TAURI__){
    var ping=function(){if(api().watchdogPing)api().watchdogPing().catch(function(){});};
    ping();window.setInterval(ping,3000);
    window.addEventListener('pagehide',function(){if(api().watchdogDisarm)api().watchdogDisarm().catch(function(){});});
  }

  function start(){
    if(dirty){
      var when=new Date(prev).toLocaleString('ru-RU');
      var rep='Прошлый запуск завершился неправильно.\nПоследний признак работы: '+when+'\nОкно: '+navigator.userAgent;
      var go=function(t){
        t=(t||'').trim();if(t){seenLog=t;rep+='\n\nЖурнал аварий:\n'+t;}
        show('Прошлый запуск завершился неправильно','LiveAssist в прошлый раз закрылся не так, как обычно: завис, был закрыт принудительно или вылетел. «Безопасный запуск» откроет программу с выключенными сервером для OBS, подключениями, оповещениями, чатом, музыкой, микшером и VR-виджетом (ваши настройки не удаляются). В нём можно выключить подозрительное и выйти обратно. «Обычный запуск» — как всегда.',rep,'launch');
      };
      if(api().crashLogRead) api().crashLogRead().then(go,function(){go('');}); else go('');
    }
    window.setTimeout(function(){pollLog(true);},1500);
    window.setInterval(pollLog,10000);
    devPanel();
    safeBar();
  }

  // 4. Проверка работоспособности (кнопка в «Режиме разработчика»).
  function check(name,fn){
    return new Promise(function(res){
      var done=false,t=setTimeout(function(){if(!done){done=true;res({n:name,ok:false,d:'нет ответа за 4 с'});}},4000);
      Promise.resolve().then(fn).then(function(d){if(!done){done=true;clearTimeout(t);res({n:name,ok:true,d:d||''});}},
        function(e){if(!done){done=true;clearTimeout(t);res({n:name,ok:false,d:esc(e&&e.message||e)});}});
    });
  }
  function runChecks(){
    var inApp=!!(window.__TAURI__&&window.__TAURI__.tauri);
    var faces=['idle','happy','surprised','sad','angry'];
    var list=[
      check('Связь с программой (Rust)',function(){
        if(!inApp) return 'режим предпросмотра (в браузере)';
        return api().migrateStatus().then(function(){return 'отвечает';});
      }),
      check('Журнал аварий',function(){
        if(!inApp) return 'в браузере недоступно';
        if(!api().crashLogRead) throw new Error('нет метода в api.js');
        return api().crashLogRead().then(function(t){t=(t||'').trim();if(t)throw new Error('в журнале есть записи: '+t.split('\n').pop());return 'чисто';});
      }),
      check('Хранилище настроек',function(){
        ls('ffla-test','1');if(ls('ffla-test')!=='1')throw new Error('не сохраняется');ls('ffla-test',null);return 'работает';
      }),
      check('Картинки маскота',function(){
        return Promise.all(faces.map(function(f){return new Promise(function(ok,bad){var i=new Image();i.onload=ok;i.onerror=function(){bad(new Error('нет fox-'+f+'.png'));};i.src='assets/mascot/fox-'+f+'.png';});})).then(function(){return faces.length+' из '+faces.length;});
      }),
      check('Страницы интерфейса',function(){
        var links=[].slice.call(document.querySelectorAll('#nav a[data-p]'));
        var bad=[];links.forEach(function(a){var id=a.getAttribute('data-p');if(id&&!document.getElementById(id))bad.push(id);});
        if(bad.length)throw new Error('нет страниц: '+bad.join(', '));return 'меню связано со страницами ('+links.length+')';
      }),
      check('Ошибки интерфейса за сеанс',function(){
        if(ERRS.length)throw new Error(ERRS.length+' шт., последняя: '+ERRS[ERRS.length-1]);return 'нет';
      })
    ];
    return Promise.all(list);
  }
  function devPanel(){
    var panel=document.getElementById('devPanel');if(!panel||document.getElementById('hcRun'))return;
    var row=document.createElement('div');row.className='set-row set-col';
    row.innerHTML='<div class="set-t"><b>Проверка работоспособности</b><span class="mu">Быстро проверяет связь с программой, журнал аварий, хранилище, картинки и ошибки интерфейса</span></div>'+
      '<div class="crash-btns" style="justify-content:flex-start"><button type="button" class="pri" id="hcRun">Проверить</button><button type="button" id="hcTest">Показать окно сбоя (тест)</button></div><ul class="hc-list" id="hcList"></ul>';
    panel.insertBefore(row,panel.firstChild);
    var ul=row.querySelector('#hcList');
    row.querySelector('#hcRun').onclick=function(){
      var b=this;b.disabled=true;ul.textContent='Проверяю…';
      runChecks().then(function(r){
        ul.textContent='';
        r.forEach(function(x){var li=document.createElement('li'),i=document.createElement('i'),n=document.createElement('b'),s=document.createElement('span');
          i.textContent=x.ok?'✅':'⚠️';n.textContent=x.n;s.textContent=x.d;li.appendChild(i);li.appendChild(n);li.appendChild(s);ul.appendChild(li);});
        b.disabled=false;
      });
    };
    row.querySelector('#hcTest').onclick=function(){show('Приложение экстренно завершило работу','Это проверочное окно: на самом деле ничего не сломалось.','Тестовый отчёт: сбоя нет.');};
  }
  if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',start);else start();
})();

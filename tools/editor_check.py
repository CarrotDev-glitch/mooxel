# Edit the v1 samples through the engine, then open them in the fixed HTML editor.
#   cargo build --release -p mx-ffi && python3 tools/editor_check.py /path/to/Mooxel-S_fixed.html [labels...]
# A full run takes over 5 minutes. In the sandbox pass labels: "basic" plus any keys of `typed`.
import ctypes as C,json,os,sys,pathlib
os.chdir(pathlib.Path(__file__).resolve().parent.parent)
APP=pathlib.Path(sys.argv[1]).resolve().as_uri()
L=C.CDLL('target/release/libmx_ffi.so')
L.mx_open.restype=C.c_void_p; L.mx_export.restype=C.c_void_p; L.mx_apply.argtypes=[C.c_void_p,C.c_char_p]; L.mx_export.argtypes=[C.c_void_p]
def edit(name,cmds):
    s=L.mx_open(open(f'crates/mx-import/tests/data/{name}.mooxel.json','rb').read())
    for c in cmds: assert L.mx_apply(s,json.dumps(c).encode())==0,c
    return C.string_at(L.mx_export(s)).decode()
def raw(name,i):
    return json.load(open(f'crates/mx-import/tests/data/{name}.mooxel.json'))['doc']['layers'][i]
def copy_of(name,i,new):
    m=raw(name,i); m.pop('id'); kind=m.pop('type'); label=m['data'].pop('layerName')
    return {'AddLayer':{'parent':None,'index':2,'layer':{'id':new,'kind':kind,'name':label+' copy','keys':None,'children':None,'extra':m}}}
def E(kind,**a): return {'Edit':{kind:a}}
one={'id':'el-new-1'}
cases={'text_keys':[{'RemoveLayer':{'id':'el-new-2'}},{'SetName':{'id':'el-new-1','name':'Renamed'}},{'SetDuration':{'seconds':9}}],
 'fx_mask':[{'RemoveLayer':{'id':'el-new-1'}}],'video':[{'SetDuration':{'seconds':8}}]}
typed={
 'untouched':('fx_mask',[]),
 'fx_removed':('fx_mask',[E('Effects',effects=[],**one),E('Masks',masks=[],**one)]),
 'fx_changed':('fx_mask',[E('Effects',effects=[{'u':'xmy43226j1','id':'gblur','on':True,'p':{'amt':12}}],**one),E('Blend',mode='multiply',**one)]),
 'masks_changed':('fx_mask',[E('Masks',masks=[{'mode':'add','pts':[[0,0,0,0,0,0],[1,0,0,0,0,0],[1,0.25,0,0,0,0]],'u':'m1','n':'Mask','inv':0,'closed':1,'vis':1,'c':0,'o':100,'f':0,'e':0}],**one)]),
 'resized_masked':('fx_mask',[E('Style',property='width',value='160px',**one)]),
 'duplicated':('fx_mask',[E('Blend',mode='screen',**one),copy_of('fx_mask',0,'el-new-3')]),
 'copy_after_blend':('fx_mask',[copy_of('fx_mask',0,'el-new-3')]),
 'text_edit':('text_keys',[E('Text',text='Edited <ok>',**one),E('Style',property='color',value='rgb(10, 200, 30)',**one),E('Style',property='left',value='33px',**one),
     E('Style',id='el-new-2',property='background',value='rgb(1, 2, 250)'),E('Style',id='el-new-2',property='width',value='150px')]),
 'muted':('video',[E('MediaData',key='vMuted',value='1',**one)])}
READ='''()=>({layers:[...document.querySelectorAll('#artboard .scene-el')].map(e=>{const c=getComputedStyle(e),m=e.querySelector('video');return {id:e.id,text:e.dataset.newelType==='text'?e.textContent:undefined,
  left:e.style.left,width:e.style.width,color:e.style.color,bg:e.style.backgroundColor,filter:e.style.filter,mask:(e.style.maskImage||'').length,maskSize:e.style.maskSize||undefined,maskPath:(decodeURIComponent(e.style.maskImage||'').match(/ d="([^"]{0,30})/)||[])[1],g:undefined,
  fx:e.dataset.mfx&&JSON.parse(e.dataset.mfx)[0].p.amt,masks:e.dataset.mfMasks?JSON.parse(e.dataset.mfMasks).length:0,blend:e.dataset.mfBlend,mix:c.mixBlendMode,muted:m?m.dataset.vMuted:undefined}})})'''
from playwright.sync_api import sync_playwright
with sync_playwright() as pw:
    b=pw.chromium.launch(args=['--use-gl=angle','--use-angle=swiftshader','--enable-unsafe-swiftshader','--ignore-gpu-blocklist'])
    only=sys.argv[2:]
    for n,c in ({} if only and "basic" not in only else cases).items():
        t=edit(n,c); p=b.new_context(viewport={'width':1600,'height':900}).new_page(); err=[]
        p.on('pageerror',lambda e:err.append(e.message)); p.route('http*://**/*',lambda r:r.abort())
        def boot(): p.wait_for_function('window._mfAutosave&&window._mfCapture',timeout=90000); p.wait_for_timeout(7000)
        p.goto(APP); boot()
        p.evaluate('t=>_mfAutosave.openText(t)',t); p.reload(); boot()
        print(n,p.evaluate("()=>({layers:[...document.querySelectorAll('#artboard .scene-el')].map(e=>e.id+':'+e.dataset.layerName),duration:_mfDuration(),status:document.getElementById('saveStatusText').textContent})"),'errors',err[:3])
    for label,(n,c) in typed.items():
        if only and label not in only: continue
        t=edit(n,c); p=b.new_context(viewport={'width':1600,'height':900}).new_page(); err=[]
        p.on('pageerror',lambda e:err.append(e.message)); p.route('http*://**/*',lambda r:r.abort())
        def boot(): p.wait_for_function('window._mfAutosave&&window._mfCapture',timeout=90000); p.wait_for_timeout(7000)
        p.goto(APP); boot(); p.evaluate('t=>_mfAutosave.openText(t)',t); p.reload(); boot()
        print(label,json.dumps(p.evaluate(READ)['layers']),'errors',err[:3],flush=True)
    b.close()

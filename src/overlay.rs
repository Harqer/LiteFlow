//! Small non-activating, draggable X11 overlay. No compositor, webview or UI runtime.
use anyhow::{bail,Result};
use std::{os::raw::{c_char,c_int,c_long,c_uint,c_ulong,c_void},path::PathBuf,time::{Duration,Instant}};
type Display=c_void;
type Gc=*mut c_void;
const SIZE:c_int=52;
const EXPOSE:c_int=12;
const PRESS:c_int=4;
const RELEASE:c_int=5;
const MOTION:c_int=6;
// X11 automatically grabs the pointer from ButtonPress until the buttons are
// released. Only request motion while button 1 is held; never grab the keyboard.
const EVENT_MASK:c_long=(1<<15)|(1<<2)|(1<<3)|(1<<8);
const XC_FLEUR:c_uint=52;
const MAX_EVENTS_PER_TICK:usize=64;
#[repr(C)]
struct Attributes {
    background_pixmap:c_ulong,background_pixel:c_ulong,border_pixmap:c_ulong,border_pixel:c_ulong,
    bit_gravity:c_int,win_gravity:c_int,backing_store:c_int,backing_planes:c_ulong,backing_pixel:c_ulong,
    save_under:c_int,event_mask:c_long,do_not_propagate_mask:c_long,override_redirect:c_int,
    colormap:c_ulong,cursor:c_ulong,
}
#[repr(C)]
struct PointerEvent {
    kind:c_int,serial:c_ulong,send_event:c_int,display:*mut Display,
    window:c_ulong,root:c_ulong,subwindow:c_ulong,time:c_ulong,
    x:c_int,y:c_int,x_root:c_int,y_root:c_int,state:c_uint,button:c_uint,same_screen:c_int,
}
#[repr(C)]
struct Rect {x:i16,y:i16,width:u16,height:u16}
#[link(name="X11")]
extern "C" {
    fn XOpenDisplay(name:*const c_char)->*mut Display;
    fn XCloseDisplay(d:*mut Display)->c_int;
    fn XDefaultScreen(d:*mut Display)->c_int;
    fn XDefaultRootWindow(d:*mut Display)->c_ulong;
    fn XDefaultDepth(d:*mut Display,screen:c_int)->c_int;
    fn XDisplayWidth(d:*mut Display,screen:c_int)->c_int;
    fn XDisplayHeight(d:*mut Display,screen:c_int)->c_int;
    fn XCreateSimpleWindow(d:*mut Display,parent:c_ulong,x:c_int,y:c_int,width:c_uint,height:c_uint,border_width:c_uint,border:c_ulong,background:c_ulong)->c_ulong;
    fn XChangeWindowAttributes(d:*mut Display,w:c_ulong,mask:c_ulong,a:*mut Attributes)->c_int;
    fn XStoreName(d:*mut Display,w:c_ulong,name:*const c_char)->c_int;
    fn XSelectInput(d:*mut Display,w:c_ulong,mask:c_long)->c_int;
    fn XCreateFontCursor(d:*mut Display,shape:c_uint)->c_ulong;
    fn XDefineCursor(d:*mut Display,w:c_ulong,cursor:c_ulong)->c_int;
    fn XFreeCursor(d:*mut Display,cursor:c_ulong)->c_int;
    fn XMapRaised(d:*mut Display,w:c_ulong)->c_int;
    fn XMoveWindow(d:*mut Display,w:c_ulong,x:c_int,y:c_int)->c_int;
    fn XDestroyWindow(d:*mut Display,w:c_ulong)->c_int;
    fn XCreateGC(d:*mut Display,w:c_ulong,mask:c_ulong,values:*mut c_void)->Gc;
    fn XFreeGC(d:*mut Display,gc:Gc)->c_int;
    fn XCreatePixmap(d:*mut Display,w:c_ulong,width:c_uint,height:c_uint,depth:c_uint)->c_ulong;
    fn XFreePixmap(d:*mut Display,p:c_ulong)->c_int;
    fn XSetForeground(d:*mut Display,gc:Gc,color:c_ulong)->c_int;
    fn XFillRectangle(d:*mut Display,w:c_ulong,gc:Gc,x:c_int,y:c_int,width:c_uint,height:c_uint)->c_int;
    fn XFillArc(d:*mut Display,w:c_ulong,gc:Gc,x:c_int,y:c_int,width:c_uint,height:c_uint,a:c_int,b:c_int)->c_int;
    fn XDrawArc(d:*mut Display,w:c_ulong,gc:Gc,x:c_int,y:c_int,width:c_uint,height:c_uint,a:c_int,b:c_int)->c_int;
    fn XDrawLine(d:*mut Display,w:c_ulong,gc:Gc,x1:c_int,y1:c_int,x2:c_int,y2:c_int)->c_int;
    fn XSetLineAttributes(d:*mut Display,gc:Gc,width:c_uint,line_style:c_int,cap_style:c_int,join_style:c_int)->c_int;
    fn XCopyArea(d:*mut Display,src:c_ulong,dst:c_ulong,gc:Gc,sx:c_int,sy:c_int,w:c_uint,h:c_uint,dx:c_int,dy:c_int)->c_int;
    fn XPending(d:*mut Display)->c_int;
    fn XNextEvent(d:*mut Display,event:*mut c_void)->c_int;
    fn XFlush(d:*mut Display)->c_int;
}
#[link(name="Xext")]
extern "C" {
    fn XShapeQueryExtension(d:*mut Display,event:*mut c_int,error:*mut c_int)->c_int;
    fn XShapeCombineRectangles(d:*mut Display,w:c_ulong,kind:c_int,x:c_int,y:c_int,r:*mut Rect,n:c_int,op:c_int,ordering:c_int);
}
const DARK:c_ulong=0x18202c;
const LIGHT:c_ulong=0xe5eaf2;
const GREEN:c_ulong=0x83e3b3;
const BLUE:c_ulong=0x9dbbff;
const AMBER:c_ulong=0xffd18b;
const RED:c_ulong=0xff8a8a;
pub struct Overlay {
    d:*mut Display,w:c_ulong,buffer:c_ulong,gc:Gc,
    x:c_int,y:c_int,width:c_int,height:c_int,drag:Option<Drag>,
    position:Option<PathBuf>,last:Option<(u8,u8)>,last_frame:Instant,frame:u32,
    shown_feedback:u8,feedback_since:Instant,
}
pub fn heights(level:u8)->[u32;5] {
    // A bounded microphone envelope, not a canned random animation.
    let n=(level as f32/255.0).sqrt();
    [0.40,0.73,1.0,0.73,0.40].map(|weight| (3.0+23.0*n*weight).round() as u32)
}
fn position_path()->Option<PathBuf>{
    let root=std::env::var_os("XDG_STATE_HOME").map(PathBuf::from)
        .or_else(||std::env::var_os("HOME").map(|h|PathBuf::from(h).join(".local/state")))?;
    Some(root.join("liteflow-rust/overlay-position"))
}
fn clamp_pos(x:i32,y:i32,w:i32,h:i32)->(i32,i32){
    (x.clamp(0,(w-SIZE).max(0)),y.clamp(0,(h-SIZE).max(0)))
}
#[derive(Clone,Copy)]
struct Drag {
    offset:(i32,i32),
    origin:(i32,i32),
}
impl Drag {
    fn target(self,root:(i32,i32),width:i32,height:i32)->(i32,i32){
        clamp_pos(root.0-self.offset.0,root.1-self.offset.1,width,height)
    }
}
impl Overlay {
    pub fn open()->Result<Self>{
        unsafe{
            let d=XOpenDisplay(std::ptr::null());
            if d.is_null(){bail!("Cannot open display for ParrotFlow indicator");}
            let (mut ev,mut err)=(0,0);
            if XShapeQueryExtension(d,&mut ev,&mut err)==0{XCloseDisplay(d);bail!("X11 Shape extension unavailable");}
            let screen=XDefaultScreen(d);
            let width=XDisplayWidth(d,screen);let height=XDisplayHeight(d,screen);
            let position=position_path();
            let saved=position.as_ref().and_then(|p|std::fs::read_to_string(p).ok()).and_then(|s|{
                let mut v=s.split_whitespace();Some((v.next()?.parse().ok()?,v.next()?.parse().ok()?))
            }).unwrap_or((width-SIZE-28,height-SIZE-76));
            let (x,y)=clamp_pos(saved.0,saved.1,width,height);
            let w=XCreateSimpleWindow(d,XDefaultRootWindow(d),x,y,SIZE as u32,SIZE as u32,0,DARK,DARK);
            let mut attrs:Attributes=std::mem::zeroed();
            attrs.override_redirect=1;
            // Override-redirect: never enters the focus/taskbar/window-manager cycle.
            XChangeWindowAttributes(d,w,1<<9,&mut attrs);
            XStoreName(d,w,b"ParrotFlow indicator\0".as_ptr().cast());
            XSelectInput(d,w,EVENT_MASK);
            // A native move cursor makes the existing circular surface discoverable.
            let cursor=XCreateFontCursor(d,XC_FLEUR);
            if cursor!=0{XDefineCursor(d,w,cursor);XFreeCursor(d,cursor);}
            let mut shape:Vec<Rect>=(0..SIZE).map(|y|{
                let dy=y as f64+0.5-SIZE as f64/2.0;
                let span=((SIZE as f64/2.0).powi(2)-dy*dy).sqrt();
                let left=(SIZE as f64/2.0-span).ceil() as i16;
                Rect{x:left,y:y as i16,width:(SIZE-2*left as i32).max(1) as u16,height:1}
            }).collect();
            XShapeCombineRectangles(d,w,0,0,0,shape.as_mut_ptr(),shape.len() as c_int,0,0);
            XShapeCombineRectangles(d,w,2,0,0,shape.as_mut_ptr(),shape.len() as c_int,0,0);
            let gc=XCreateGC(d,w,0,std::ptr::null_mut());
            let buffer=XCreatePixmap(d,w,SIZE as u32,SIZE as u32,XDefaultDepth(d,screen) as u32);
            if gc.is_null()||buffer==0{XCloseDisplay(d);bail!("Cannot allocate indicator drawing resources");}
            XMapRaised(d,w);XFlush(d);
            Ok(Self{d,w,buffer,gc,x,y,width,height,drag:None,position,last:None,
                last_frame:Instant::now(),frame:0,shown_feedback:0,feedback_since:Instant::now()})
        }
    }
    fn move_drag(&mut self,drag:Drag,root:(i32,i32))->bool{
        let (x,y)=drag.target(root,self.width,self.height);
        if (x,y)!=(self.x,self.y){
            self.x=x;self.y=y;
            unsafe{XMoveWindow(self.d,self.w,x,y);}
            true
        }else{false}
    }
    pub fn tick(&mut self,state:u8,level:u8,feedback:u8){
        let mut expose=false;
        let mut moved=false;
        unsafe{
            // The same control thread services F9 and the socket. Bound pointer
            // work so a continuous stream of motion cannot starve those handlers.
            for _ in 0..MAX_EVENTS_PER_TICK {
                if XPending(self.d)==0{break;}
                let mut raw=[0 as c_long;24];
                XNextEvent(self.d,raw.as_mut_ptr().cast());
                let kind=*raw.as_ptr().cast::<c_int>();
                if kind==EXPOSE{expose=true;continue;}
                if !matches!(kind,PRESS|RELEASE|MOTION){continue;}
                let p=&*raw.as_ptr().cast::<PointerEvent>();
                match kind {
                    PRESS if p.button==1 && p.same_screen!=0=>{
                        // Event-local coordinates retain the exact point grabbed.
                        self.drag=Some(Drag{offset:(p.x,p.y),origin:(self.x,self.y)});
                    },
                    MOTION if p.same_screen!=0=>if let Some(drag)=self.drag{
                        moved|=self.move_drag(drag,(p.x_root,p.y_root));
                    },
                    RELEASE if p.button==1=>if let Some(drag)=self.drag.take(){
                        // Use the release coordinates even if the server coalesced
                        // the last motion event; a plain click must not rewrite state.
                        if p.same_screen!=0{moved|=self.move_drag(drag,(p.x_root,p.y_root));}
                        if (self.x,self.y)!=drag.origin{
                            if let Some(path)=&self.position{let _=std::fs::write(path,format!("{} {}\n",self.x,self.y));}
                        }
                    },
                    _=>{}
                }
            }
            if moved{XFlush(self.d);}
        }
        if feedback!=self.shown_feedback{self.shown_feedback=feedback;self.feedback_since=Instant::now();}
        let notice=if state==super::READY && self.feedback_since.elapsed()<Duration::from_secs(3){feedback}else{0};
        let animated=matches!(state,super::LOADING|super::RECORDING|super::TRANSCRIBING|super::STOPPING);
        let changed=self.last!=Some((state,notice));
        if !expose&&!changed&&(!animated||self.last_frame.elapsed()<Duration::from_millis(50)){return;}
        if animated{self.frame=self.frame.wrapping_add(1);}
        self.last=Some((state,notice));self.last_frame=Instant::now();
        self.draw(state,level,notice);
    }
    fn color(&self,c:c_ulong){unsafe{XSetForeground(self.d,self.gc,c);}}
    fn line(&self,x:i32,y:i32,xx:i32,yy:i32){unsafe{XDrawLine(self.d,self.buffer,self.gc,x,y,xx,yy);}}
    fn draw(&self,state:u8,level:u8,notice:u8){
        unsafe{
            self.color(DARK);XFillRectangle(self.d,self.buffer,self.gc,0,0,SIZE as u32,SIZE as u32);
            XSetLineAttributes(self.d,self.gc,2,0,1,0);
            self.color(if notice==1{RED}else if notice==2{AMBER}else if state==super::RECORDING{GREEN}else{BLUE});
            XDrawArc(self.d,self.buffer,self.gc,2,2,47,47,0,360*64);
            if notice==1 {
                XSetLineAttributes(self.d,self.gc,3,0,1,0);
                self.line(26,15,26,29);XFillArc(self.d,self.buffer,self.gc,24,34,5,5,0,360*64);
            }else if notice==2{
                XSetLineAttributes(self.d,self.gc,2,0,1,0);
                XDrawLine(self.d,self.buffer,self.gc,17,19,17,35);
                self.line(17,35,35,35);self.line(35,35,35,19);self.line(17,19,22,19);self.line(30,19,35,19);
                XDrawArc(self.d,self.buffer,self.gc,22,15,8,7,0,360*64);
            }else if matches!(state,super::LOADING|super::TRANSCRIBING|super::STOPPING){
                XSetLineAttributes(self.d,self.gc,3,0,2,0);
                XDrawArc(self.d,self.buffer,self.gc,15,15,22,22,((self.frame%24)*15*64) as i32,245*64);
            }else{
                self.color(if state==super::RECORDING{GREEN}else{LIGHT});
                XSetLineAttributes(self.d,self.gc,3,0,2,0);
                let h=heights(if state==super::RECORDING{level}else{0});
                for (i,bar) in h.iter().enumerate(){
                    let x=14+i as i32*6;let half=*bar as i32/2;
                    self.line(x,26-half,x,26+half);
                }
            }
            XCopyArea(self.d,self.buffer,self.w,self.gc,0,0,SIZE as u32,SIZE as u32,0,0);XFlush(self.d);
        }
    }
}
impl Drop for Overlay{
    fn drop(&mut self){unsafe{XFreePixmap(self.d,self.buffer);XFreeGC(self.d,self.gc);XDestroyWindow(self.d,self.w);XCloseDisplay(self.d);}}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn voice_bars_follow_level(){assert_eq!(heights(0),[3;5]);assert!(heights(255)[2]>heights(40)[2]);assert!(heights(255)[2]<=26);}
    #[test] fn position_stays_visible(){assert_eq!(clamp_pos(-2,2000,800,600),(0,548));}
    #[test] fn drag_preserves_grab_offset_and_final_release(){
        let drag=Drag{offset:(12,20),origin:(720,472)};
        assert_eq!(drag.target((732,492),800,600),drag.origin);
        assert_eq!(drag.target((312,220),800,600),(300,200));
        assert_eq!(drag.target((212,120),800,600),(200,100));
    }
    #[test] fn drag_clamps_edges_and_small_displays(){
        let drag=Drag{offset:(26,26),origin:(0,0)};
        assert_eq!(drag.target((0,0),800,600),(0,0));
        assert_eq!(drag.target((800,600),800,600),(748,548));
        assert_eq!(drag.target((50,50),40,40),(0,0));
    }
}

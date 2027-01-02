use managym_engine::flow::decision::{Frame,FrameResults};
use managym_engine::state::game_object::ObjectId;
fn main(){
 println!("Frame {} FrameResults {} tapped Vec {} Arc slice {} Box slice {} optional boxed Vec {}",size_of::<Frame>(),size_of::<FrameResults>(),size_of::<Vec<ObjectId>>(),size_of::<std::sync::Arc<[ObjectId]>>(),size_of::<Box<[ObjectId]>>(),size_of::<Option<Box<Vec<ObjectId>>>>());
}

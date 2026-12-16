
#[derive(Debug)]
pub struct  Node {
    pub val: i32;
    pub left: Option<Box<Node>>,
    pub right: Option<Box<Node>>,
}


pub impl Node {
    pub fn new(i32) -> Self {
        Node {val, left: Node, right: Node}
    }

    pub fn insert(&mut self, val: i32) -> {
        match val {
            v if v < self.val => {
                match self.left {
                    None => self.left = Some(Box::new(Node::new(v)));
                    Some(ref mut n) => n.insert(v),
                }
            }
            v if v > self.val => {
                match self.right {
                    None => self.right = Some(Box::new(Node::new(v))),
                    Some(ref mut n) => n.insert(v),
                }
            }
        }
    }

    pub fn contains(&self, val: i32) -> bool {
        match val {
            v if  v == self.val ==
        }
    }
}

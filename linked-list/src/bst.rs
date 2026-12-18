pub struct TreeNode {
    value: i32,
    pub left: Option<Box<TreeNode>>,
    pub right: Option<Box<TreeNode>>,
}

pub struct Bst {
    pub root: Option<Box<TreeNode>>,
}

impl Bst {
    pub fn new() -> Self {
        Bst { root: None }
    }

    pub fn insert(&mut self, v: i32) {
        if self.root.is_none() {
            self.root = Some(Box::new(TreeNode {
                value: v,
                left: None,
                right: None,
            }));
            return;
        }
        let mut ptr = self.root.as_mut();

        loop {
            match ptr {
                None => {
                    break;
                }
                Some(node) if node.value < v => {
                    if node.right.is_none() {
                        node.right = Some(Box::new(TreeNode {
                            value: v,
                            left: None,
                            right: None,
                        }));
                        break;
                    } else {
                        ptr = node.right.as_mut();
                    }
                }
                Some(node) if node.value > v => {
                    if node.left.is_none() {
                        node.left = Some(Box::new(TreeNode {
                            value: v,
                            left: None,
                            right: None,
                        }));
                        return;
                    } else {
                        ptr = node.left.as_mut();
                    }
                }
                _ => {
                    break;
                }
            };
        }
    }

    pub fn find(&self, v: i32) -> bool {
        if self.root.is_none() {
            return false;
        }

        let mut ptr = self.root.as_ref();

        loop {
            match ptr {
                None => {
                    return false;
                }
                Some(node) if node.value == v => {
                    return true;
                }
                Some(node) if node.value < v => {
                    if node.right.is_none() {
                        return false;
                    }
                    ptr = node.right.as_ref();
                }
                Some(node) if node.value > v => {
                    if node.left.is_none() {
                        return false;
                    }
                    ptr = node.left.as_ref();
                }
                Some(_) => {
                    return false;
                }
            }
        }
    }

    pub fn walk_in_order(&self) -> Vec<i32> {
        let mut vec: Vec<i32> = Vec::new();
        if self.root.is_none() {
            return vec;
        }
        let node = self.root.as_ref();
        self.walk_in_helper(node, vec.as_mut());
        vec
    }

    fn walk_in_helper(&self, node: Option<&Box<TreeNode>>, out: &mut Vec<i32>) {
        if node.is_none() {
            return;
        }
        self.walk_in_helper(node.unwrap().left.as_ref(), out);
        out.push(node.unwrap().value);
        self.walk_in_helper(node.unwrap().right.as_ref(), out);
    }
}

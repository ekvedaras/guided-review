/// Adds up a cart.
pub fn total(cart: &Cart) -> Result<u64, Overflow> {
    let mut sum = 0u64;
    for line in &cart.lines {
        // a line is a price and a quantity
        sum = sum.checked_add(line.price * line.quantity).ok_or(Overflow)?;
    }
    println!("total is {sum}");
    Ok(sum)
}

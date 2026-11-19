x :: Integer
x = -80538738812075974

y :: Integer
y = 80435758145817515

z :: Integer
z = 12602123297335631

cube :: Integer -> Integer
cube n = n * n * n

main :: IO ()
main = do
  print (cube x)
  print (cube y)
  print (cube z)
  print (cube x + cube y + cube z)

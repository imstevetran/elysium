export function twice(s) {
  return s + s;
}

export const shout = function (s) {
  return s.toUpperCase();
};

const quiet = (s) => s.toLowerCase();

export { quiet };

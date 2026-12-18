import { ListSkeleton } from "@/components/Skeletons";

export default function Loading() {
  return <ListSkeleton label="Loading the AI models" rows={8} cols={5} />;
}
